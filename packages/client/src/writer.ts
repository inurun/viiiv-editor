import type { Text } from "@viiiv/i18n";
import { toggled, type SlotValue, type UiNode } from "@viiiv/ui-tree";

import { modelOf, type Draft, type NextSpeaker } from "./draft.ts";
import { usePanel, useValue } from "./hooks.ts";
import type { Kind } from "./panel.ts";
import type { Workspace } from "./workspace.ts";

// The Host sets no more rows at once.
const MAX_ROWS = 1_000;

export type Entry = { kind: Kind; text: string; speaker?: string };

function runsOf(entries: readonly Entry[]) {
  const runs: { kind: Kind; texts: string[]; speakers: (string | undefined)[] }[] = [];
  for (const { kind, text, speaker } of entries) {
    if (runs.at(-1)?.kind !== kind) runs.push({ kind, texts: [], speakers: [] });
    const run = runs.at(-1)!;
    run.texts.push(text);
    run.speakers.push(speaker);
  }
  return runs;
}

// Puts what is written into the Script where the draft is.
export function createWriter({
  draft,
  workspace: { error, insert, rows, setSlots },
  onAdded,
  onMissed,
}: {
  draft: Draft;
  workspace: Workspace;
  onAdded: () => void;
  // Hears how many lines did not get their speaker.
  onMissed: (count: number) => void;
}) {
  // Tells how many of the rows did not get the value.
  async function assign(at: Omit<NextSpeaker, "value">, to: readonly number[], value: SlotValue) {
    let missed = 0;
    for (let from = 0; from < to.length; from += MAX_ROWS) {
      const part = to.slice(from, from + MAX_ROWS);
      if (!(await setSlots({ ...at, surface: "line-form" }, part, value))) missed += part.length;
    }
    return missed;
  }

  // Puts each run of lines or sections as one, and tells how many are there and why the rest is not.
  // `cast` is the plugin that knows the speakers of the entries.
  async function put(entries: readonly Entry[], cast: string | null = null) {
    const voice = draft.voice.get();
    let reason: Text = "";
    const insertAt = async (place: number | null) => {
      let last = place;
      let count = 0;
      const speaking = new Map<string, number[]>();
      const unnamed: number[] = [];
      for (const { kind, texts, speakers } of runsOf(entries)) {
        const model = kind === "line" ? modelOf(last, rows) : undefined;
        const added = await insert(last, kind, texts, model);
        if (added === null) {
          // The speakers that are set below would hide it.
          reason = error.get();
          break;
        }
        last = added;
        count += texts.length;
        if (kind === "section") continue;
        // The Host numbers the rows of one insertion without a gap.
        speakers.forEach((id, at) => {
          const row = added - speakers.length + 1 + at;
          if (id === undefined) unnamed.push(row);
          else speaking.set(id, [...(speaking.get(id) ?? []), row]);
        });
      }
      let missed = 0;
      if (voice) {
        missed += await assign({ plugin: voice.plugin, slot: voice.slot }, unnamed, voice.value);
      }
      if (cast !== null) {
        for (const [id, to] of speaking) {
          missed += await assign({ plugin: cast, slot: "speaker" }, to, [id]);
        }
      }
      if (missed > 0) onMissed(missed);
      return last === null || count === 0 ? null : { last, count };
    };
    const count = await draft.put(insertAt, rows.view);
    if (count > 0) onAdded();
    return { count, reason };
  }

  return {
    put,
    // Puts what is typed in the form.
    async add() {
      const [text, kind] = [draft.text.get(), draft.kind.get()];
      if (text.trim() === "") return;
      draft.text.set("");
      draft.kind.set("line");
      if ((await put([{ kind, text }])).count > 0) return;
      // Whatever was typed meanwhile is worth more than a second try.
      if (draft.text.get() === "") draft.text.set(text);
      draft.kind.set(kind);
    },
  };
}

type Group = Extract<UiNode, { kind: "toggle-group" }>;

const isGroup = (node: UiNode): node is Group => node.kind === "toggle-group";

// Who will speak the next line. The line before it tells who can, and speaks unless a person says otherwise.
export function useNextSpeakers(
  { panels }: Workspace,
  draft: Draft,
  model: number | undefined,
  speakers: readonly string[],
) {
  const panel = usePanel(panels, "line-form", model ?? null);
  const voice = useValue(draft.voice);
  const plugins = panel?.plugins.filter(({ plugin }) => speakers.includes(plugin)) ?? [];
  return plugins.flatMap(({ plugin, tree }) =>
    (tree ?? []).filter(isGroup).map((node) => {
      const isIts = voice?.plugin === plugin && voice.slot === node.slot;
      const values = isIts ? ((voice.value as readonly string[] | null) ?? []) : node.values;
      return {
        key: `${plugin} ${node.slot}`,
        node,
        values,
        press(pressed: string) {
          const value = toggled(node, values, pressed);
          const isDefault = JSON.stringify(value ?? []) === JSON.stringify(node.values);
          draft.voice.set(isDefault ? null : { plugin, slot: node.slot, value });
        },
      };
    }),
  );
}

import { PlusIcon } from "@phosphor-icons/react/dist/csr/Plus";
import { useValue, useView, type Kind, type Workspace } from "@viiiv/client";
import type { SlotValue } from "@viiiv/ui-tree";
import { useLayoutEffect, useState, type RefObject } from "react";

import { isComposing } from "../keys";
import { ShortNames } from "../plugin/TreeView";
import { Button, IconButton } from "../ui/Button";
import { Choice } from "../ui/ToggleGroup";
import { DraftSpeakers } from "./DraftSpeakers";
import { modelOf, type Draft, type Voice } from "./draft";
import { parsePasted, type Entry, type Pasted } from "./paste";
import { PasteDialog } from "./PasteDialog";
import type { Speakers } from "./RowList";
import type { Cast } from "./speakers";

const KINDS: { value: Kind; label: string }[] = [
  { value: "line", label: "Line" },
  { value: "section", label: "Section" },
];

// The Host sets no more rows at once.
const MAX_ROWS = 1_000;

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

// Writes the next line where it will be.
export function DraftForm({
  draft,
  workspace,
  isOnline,
  speakers,
  openSpeakers,
  ref,
  onAdded,
}: {
  draft: Draft;
  workspace: Workspace;
  isOnline: boolean;
  speakers: Speakers;
  openSpeakers: () => void;
  ref: RefObject<HTMLInputElement | null>;
  onAdded: () => void;
}) {
  const { error, insert, rows, select, setSlots } = workspace;
  const after = useValue(draft.after);
  // Another row may be the model once others are loaded.
  useView(rows);
  const text = useValue(draft.text);
  const kind = useValue(draft.kind);
  const [pasted, setPasted] = useState<readonly Pasted[] | null>(null);

  useLayoutEffect(() => {
    if (draft.hasFocus.get() && document.activeElement === document.body) ref.current?.focus();
  }, [draft, ref]);

  async function assign(at: Omit<Voice, "value">, to: readonly number[], value: SlotValue) {
    for (let from = 0; from < to.length; from += MAX_ROWS) {
      const part = to.slice(from, from + MAX_ROWS);
      if (!(await setSlots({ ...at, surface: "line-form" }, part, value))) return;
    }
  }

  // Puts each run of lines or sections as one, and tells whether all of them are there.
  async function put(entries: readonly Entry[], cast: Cast | null = null) {
    const voice = draft.voice.get();
    const insertAt = async (place: number | null) => {
      let last = place;
      const speaking = new Map<string, number[]>();
      const unnamed: number[] = [];
      for (const { kind: as, texts, speakers: ids } of runsOf(entries)) {
        const model = as === "line" ? modelOf(last, rows) : undefined;
        const added = await insert(last, as, texts, model);
        if (added === null) return null;
        last = added;
        if (as === "section") continue;
        // The Host numbers the rows of one insertion without a gap.
        ids.forEach((id, at) => {
          const row = added - ids.length + 1 + at;
          if (id === undefined) unnamed.push(row);
          else speaking.set(id, [...(speaking.get(id) ?? []), row]);
        });
      }
      if (voice) await assign({ plugin: voice.plugin, slot: voice.slot }, unnamed, voice.value);
      if (cast) {
        for (const [id, to] of speaking) {
          await assign({ plugin: cast.plugin, slot: "speaker" }, to, [id]);
        }
      }
      return last;
    };
    const isDone = await draft.put(entries.length, insertAt, rows.view);
    if (isDone) onAdded();
    return isDone;
  }

  async function add() {
    if (text.trim() === "") return;
    draft.text.set("");
    draft.kind.set("line");
    if (await put([{ kind, text }])) return;
    // Whatever was typed meanwhile is worth more than a second try.
    if (draft.text.get() === "") draft.text.set(text);
    draft.kind.set(kind);
  }

  async function putPasted(entries: readonly Entry[], cast: Cast | null) {
    if (!(await put(entries, cast))) throw error.get();
  }

  return (
    <div className="entry draft">
      <span className="text">
        <input
          aria-label="Next line"
          disabled={!isOnline}
          onChange={(event) => draft.text.set(event.target.value)}
          onContextMenu={(event) => event.stopPropagation()}
          onBlur={() => {
            draft.hasFocus.set(false);
          }}
          onFocus={() => {
            draft.hasFocus.set(true);
            select(null);
          }}
          onKeyDown={(event) => {
            if (isComposing(event)) return;
            if (event.key === "Enter") void add();
            if (event.key === "Escape") draft.move(null, rows.view());
          }}
          onPaste={(event) => {
            const lines = parsePasted(event.clipboardData.getData("text/plain"));
            if (lines.length < 2) return;
            event.preventDefault();
            setPasted(lines);
          }}
          placeholder={kind === "line" ? "Line" : "Section"}
          ref={ref}
          value={text}
        />
      </span>
      <div className="controls">
        {kind === "line" && speakers && (
          <>
            <span className="speakers">
              <ShortNames value>
                <DraftSpeakers
                  draft={draft}
                  model={modelOf(after, rows)}
                  speakers={speakers}
                  workspace={workspace}
                />
              </ShortNames>
            </span>
            <IconButton label="Add speaker" onClick={openSpeakers}>
              <PlusIcon />
            </IconButton>
          </>
        )}
        <Choice label="Kind" onChange={draft.kind.set} options={KINDS} value={kind} />
        <span className="end">
          <Button disabled={!isOnline || text.trim() === ""} onClick={() => void add()}>
            Add
          </Button>
        </span>
      </div>
      <PasteDialog
        close={() => setPasted(null)}
        pasted={pasted}
        put={putPasted}
        workspace={workspace}
      />
    </div>
  );
}

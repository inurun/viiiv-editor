import { PlusIcon } from "@phosphor-icons/react/dist/csr/Plus";
import { useValue, useView, type Kind, type Workspace } from "@viiiv/client";
import { useWords, type Text } from "@viiiv/i18n";
import type { SlotValue } from "@viiiv/ui-tree";
import { useLayoutEffect, useState, type RefObject } from "react";

import { isComposing } from "../keys";
import { ShortNames } from "../plugin/TreeView";
import { Button, IconButton } from "../ui/Button";
import { tell } from "../ui/Toaster";
import { Choice } from "../ui/ToggleGroup";
import { DraftSpeakers } from "./DraftSpeakers";
import { modelOf, type Draft, type Voice } from "./draft";
import { parsePasted, type Entry, type Pasted } from "./paste";
import { PasteDialog } from "./PasteDialog";
import type { Speakers } from "./RowList";
import type { Cast } from "./speakers";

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
  const t = useWords();
  const { error, insert, rows, select, setSlots } = workspace;
  const after = useValue(draft.after);
  // Another row may be the model once others are loaded.
  useView(rows);
  const text = useValue(draft.text);
  const kind = useValue(draft.kind);
  const kinds: { value: Kind; label: string }[] = [
    { value: "line", label: t.editor.line },
    { value: "section", label: t.editor.section },
  ];
  const [pasted, setPasted] = useState<readonly Pasted[] | null>(null);

  useLayoutEffect(() => {
    if (draft.hasFocus.get() && document.activeElement === document.body) ref.current?.focus();
  }, [draft, ref]);

  // Tells how many of the rows did not get the value.
  async function assign(at: Omit<Voice, "value">, to: readonly number[], value: SlotValue) {
    let missed = 0;
    for (let from = 0; from < to.length; from += MAX_ROWS) {
      const part = to.slice(from, from + MAX_ROWS);
      if (!(await setSlots({ ...at, surface: "line-form" }, part, value))) missed += part.length;
    }
    return missed;
  }

  // Puts each run of lines or sections as one, and tells how many are there and why the rest is not.
  async function put(entries: readonly Entry[], cast: Cast | null = null) {
    const voice = draft.voice.get();
    let reason: Text = "";
    const insertAt = async (place: number | null) => {
      let last = place;
      let count = 0;
      const speaking = new Map<string, number[]>();
      const unnamed: number[] = [];
      for (const { kind: as, texts, speakers: ids } of runsOf(entries)) {
        const model = as === "line" ? modelOf(last, rows) : undefined;
        const added = await insert(last, as, texts, model);
        if (added === null) {
          // The speakers that are set below would hide it.
          reason = error.get();
          break;
        }
        last = added;
        count += texts.length;
        if (as === "section") continue;
        // The Host numbers the rows of one insertion without a gap.
        ids.forEach((id, at) => {
          const row = added - ids.length + 1 + at;
          if (id === undefined) unnamed.push(row);
          else speaking.set(id, [...(speaking.get(id) ?? []), row]);
        });
      }
      let missed = 0;
      if (voice) {
        missed += await assign({ plugin: voice.plugin, slot: voice.slot }, unnamed, voice.value);
      }
      if (cast) {
        for (const [id, to] of speaking) {
          missed += await assign({ plugin: cast.plugin, slot: "speaker" }, to, [id]);
        }
      }
      if (missed > 0) tell(t.editor.noSpeaker(missed));
      return last === null || count === 0 ? null : { last, count };
    };
    const count = await draft.put(insertAt, rows.view);
    if (count > 0) onAdded();
    return { count, reason };
  }

  async function add() {
    if (text.trim() === "") return;
    draft.text.set("");
    draft.kind.set("line");
    if ((await put([{ kind, text }])).count > 0) return;
    // Whatever was typed meanwhile is worth more than a second try.
    if (draft.text.get() === "") draft.text.set(text);
    draft.kind.set(kind);
  }

  async function putPasted(entries: readonly Entry[], cast: Cast | null) {
    const { count, reason } = await put(entries, cast);
    const isWhole = count === entries.length;
    // A second try must not add the others again. Something else may have been pasted meanwhile.
    setPasted((now) => (now !== pasted ? now : isWhole ? null : now!.slice(count)));
    if (!isWhole) throw reason;
  }

  return (
    <div className="entry draft">
      <span className="text">
        <input
          aria-label={t.editor.nextLine}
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
          placeholder={t.editor[kind]}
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
            <IconButton label={t.cast.add} onClick={openSpeakers}>
              <PlusIcon />
            </IconButton>
          </>
        )}
        <Choice label={t.editor.kind} onChange={draft.kind.set} options={kinds} value={kind} />
        <span className="end">
          <Button disabled={!isOnline || text.trim() === ""} onClick={() => void add()}>
            {t.add}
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

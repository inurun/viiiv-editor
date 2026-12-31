import { PlusIcon } from "@phosphor-icons/react/dist/csr/Plus";
import {
  createWriter,
  modelOf,
  useValue,
  useView,
  type Cast,
  type Draft,
  type Entry,
  type Kind,
  type Workspace,
} from "@viiiv/client";
import { useWords } from "@viiiv/i18n";
import { useLayoutEffect, useState, type RefObject } from "react";

import { isComposing } from "../keys";
import { ShortNames } from "../plugin/TreeView";
import { Button, IconButton } from "../ui/Button";
import { tell } from "../ui/Toaster";
import { Choice } from "../ui/ToggleGroup";
import { DraftSpeakers } from "./DraftSpeakers";
import { parsePasted, type Pasted } from "./paste";
import { PasteDialog } from "./PasteDialog";
import type { Speakers } from "./RowList";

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
  const { rows, select } = workspace;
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

  const { put, add } = createWriter({
    draft,
    workspace,
    onAdded,
    onMissed: (count) => tell(t.editor.noSpeaker(count)),
  });

  async function putPasted(entries: readonly Entry[], cast: Cast | null) {
    const { count, reason } = await put(entries, cast?.plugin);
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

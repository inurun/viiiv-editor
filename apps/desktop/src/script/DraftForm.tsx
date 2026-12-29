import { PlusIcon } from "@phosphor-icons/react/dist/csr/Plus";
import { useValue, useView, type Kind, type Workspace } from "@viiiv/client";
import { useLayoutEffect, useState, type RefObject } from "react";

import { useAction } from "../action";
import { isComposing } from "../keys";
import { ShortNames } from "../plugin/TreeView";
import { Button, IconButton } from "../ui/Button";
import { Dialog } from "../ui/Dialog";
import { ErrorText } from "../ui/Notice";
import { Choice } from "../ui/ToggleGroup";
import { DraftSpeakers } from "./DraftSpeakers";
import { modelOf, type Draft } from "./draft";
import type { Speakers } from "./RowList";

const KINDS: { value: Kind; label: string }[] = [
  { value: "line", label: "Line" },
  { value: "section", label: "Section" },
];

const linesOf = (text: string) =>
  text
    .split(/\r\n|\r|\n/)
    .map((line) => line.trim())
    .filter((line) => line !== "");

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
  const [pasted, setPasted] = useState<readonly string[]>([]);
  const { mutate, error: refusal, isPending, reset } = useAction();

  useLayoutEffect(() => {
    if (draft.hasFocus.get() && document.activeElement === document.body) ref.current?.focus();
  }, [draft, ref]);

  async function put(texts: readonly string[], as: Kind) {
    const voice = as === "line" ? draft.voice.get() : null;
    const insertAt = async (place: number | null) => {
      const model = as === "line" ? modelOf(place, rows) : undefined;
      if (!voice) return insert(place, as, texts, model);
      // The others get the speaker of the first one, which a person has chosen.
      const [first, ...others] = texts;
      const added = await insert(place, as, [first!], model);
      if (added === null) return null;
      const { value, ...slot } = voice;
      await setSlots({ ...slot, surface: "line-form" }, [added], value);
      return others.length > 0 ? insert(added, as, others, added) : added;
    };
    const isDone = await draft.put(texts.length, insertAt, rows.view);
    if (isDone) onAdded();
    return isDone;
  }

  async function add() {
    if (text.trim() === "") return;
    draft.text.set("");
    draft.kind.set("line");
    if (await put([text], kind)) return;
    // Whatever was typed meanwhile is worth more than a second try.
    if (draft.text.get() === "") draft.text.set(text);
    draft.kind.set(kind);
  }

  function close() {
    setPasted([]);
    reset();
  }

  // What was pasted stays there if it is refused, since nothing else has it.
  const addPasted = () =>
    mutate(async () => {
      if (!(await put(pasted, "line"))) throw error.get();
      setPasted([]);
    });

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
            const lines = linesOf(event.clipboardData.getData("text/plain"));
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
      <Dialog
        isOpen={pasted.length > 0}
        onOpenChange={(isOpen) => !isOpen && close()}
        title="Paste"
      >
        <ol className="preview">
          {pasted.slice(0, 20).map((line, at) => (
            // The list never changes while it is shown.
            // oxlint-disable-next-line react/no-array-index-key
            <li key={at}>{line}</li>
          ))}
        </ol>
        {pasted.length > 20 && <p className="note">{pasted.length - 20} more</p>}
        <p className="note">Lines are added exactly as written.</p>
        <ErrorText error={refusal} />
        <div className="actions">
          <Button onClick={close}>Cancel</Button>
          <Button disabled={isPending} look="strong" onClick={addPasted}>
            Add {pasted.length}
          </Button>
        </div>
      </Dialog>
    </div>
  );
}

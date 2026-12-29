import { useValue, type Kind, type Workspace } from "@viiiv/client";
import { useLayoutEffect, useState, type RefObject } from "react";

import { useAction } from "../action";
import { isComposing } from "../keys";
import { Button } from "../ui/Button";
import { Dialog } from "../ui/Dialog";
import { ErrorText } from "../ui/Notice";
import { Choice } from "../ui/ToggleGroup";
import type { Draft } from "./draft";

const KINDS: { value: Kind; label: string }[] = [
  { value: "line", label: "台詞" },
  { value: "section", label: "区切り" },
];

const linesOf = (text: string) =>
  text
    .split(/\r\n|\r|\n/)
    .map((line) => line.trim())
    .filter((line) => line !== "");

// Writes the next line where it will be.
export function DraftForm({
  draft,
  workspace: { error, insert, rows, select },
  isOnline,
  ref,
  onAdded,
}: {
  draft: Draft;
  workspace: Workspace;
  isOnline: boolean;
  ref: RefObject<HTMLInputElement | null>;
  onAdded: () => void;
}) {
  const text = useValue(draft.text);
  const kind = useValue(draft.kind);
  const [pasted, setPasted] = useState<readonly string[]>([]);
  const { mutate, error: refusal, isPending, reset } = useAction();

  useLayoutEffect(() => {
    if (draft.hasFocus.get() && document.activeElement === document.body) ref.current?.focus();
  }, [draft, ref]);

  async function put(texts: readonly string[], as: Kind) {
    const isDone = await draft.put(texts.length, (after) => insert(after, as, texts), rows.view);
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
      <input
        aria-label="次の行"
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
        placeholder={kind === "line" ? "台詞" : "区切りの名前"}
        ref={ref}
        value={text}
      />
      <div className="controls">
        <Choice label="追加するもの" onChange={draft.kind.set} options={KINDS} value={kind} />
        <span className="end">
          <Button disabled={!isOnline || text.trim() === ""} onClick={() => void add()}>
            追加
          </Button>
        </span>
      </div>
      <Dialog
        isOpen={pasted.length > 0}
        onOpenChange={(isOpen) => !isOpen && close()}
        title="貼り付け"
      >
        <ol className="preview">
          {pasted.slice(0, 20).map((line, at) => (
            // The list never changes while it is shown.
            // oxlint-disable-next-line react/no-array-index-key
            <li key={at}>{line}</li>
          ))}
        </ol>
        {pasted.length > 20 && <p className="note">ほか {pasted.length - 20} 行</p>}
        <p className="note">話者名などの記法は読み取らず、書いてあるとおりに入れます。</p>
        <ErrorText error={refusal} />
        <div className="actions">
          <Button onClick={close}>やめる</Button>
          <Button disabled={isPending} look="strong" onClick={addPasted}>
            {pasted.length} 行を追加
          </Button>
        </div>
      </Dialog>
    </div>
  );
}

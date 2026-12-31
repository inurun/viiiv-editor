import {
  CHANGES,
  changesOf,
  MAX_DIFFERENCES,
  sidesOf,
  useScriptText,
  type Difference,
  type Plan,
  type ScriptTextEditing,
  type Workspace,
} from "@viiiv/client";
import { useWords } from "@viiiv/i18n";
import { useRef, useState } from "react";

import { useAction } from "../action";
import { Button } from "../ui/Button";
import { ConfirmDialog, Dialog } from "../ui/Dialog";
import { ErrorText } from "../ui/Notice";

type Props = { workspace: Workspace; isOnline: boolean; close: () => void };

export function TextDialog({ workspace, isOnline, close }: Props) {
  const t = useWords();
  const field = useRef<HTMLTextAreaElement>(null);
  const [isLeaving, setIsLeaving] = useState(false);
  const { mutate, error, isPending } = useAction();
  const editing = useScriptText(workspace, { run: mutate, error, isPending, close });
  const { text, isBehind } = editing;
  const leave = () => (editing.isChanged ? setIsLeaving(true) : close());

  function goTo(line: number) {
    const input = field.current;
    if (!input) return;
    const lines = input.value.split("\n");
    const start = lines.slice(0, line - 1).reduce((sum, { length }) => sum + length + 1, 0);
    // The browser scrolls to the caret only as the field gets the focus.
    input.blur();
    input.setSelectionRange(start, start);
    input.focus();
    input.setSelectionRange(start, start + (lines[line - 1]?.length ?? 0));
  }

  return (
    <>
      <Dialog
        isOpen
        onOpenChange={(isOpen) => !isOpen && leave()}
        shape="wide"
        title={t.asText.title}
      >
        <div className="as-text">
          <textarea
            aria-label={t.asText.text}
            className="input"
            onChange={(event) => editing.setText(event.target.value)}
            placeholder={text === null ? t.loading : undefined}
            readOnly={text === null || isPending}
            ref={field}
            spellCheck={false}
            value={text ?? ""}
          />
          <section aria-label={t.asText.differences} aria-live="polite">
            <ErrorText error={error} />
            {isBehind && (
              <Button disabled={!isOnline} onClick={editing.catchUp}>
                {t.asText.catchUp}
              </Button>
            )}
            <Checked editing={editing} goTo={goTo} />
          </section>
        </div>
        <div className="actions">
          <Button onClick={leave}>{t.cancel}</Button>
          <Button disabled={!isOnline || !editing.canCheck} onClick={editing.check}>
            {t.asText.check}
          </Button>
          <Button disabled={!isOnline || !editing.canApply} look="strong" onClick={editing.apply}>
            {t.asText.apply}
          </Button>
        </div>
      </Dialog>
      <ConfirmDialog
        isOpen={isLeaving}
        label={t.discard}
        note={t.asText.discardNote}
        onOpenChange={setIsLeaving}
        run={close}
        title={t.asText.discardTitle}
      />
    </>
  );
}

type GoTo = (line: number) => void;

function Checked({ editing, goTo }: { editing: ScriptTextEditing; goTo: GoTo }) {
  const t = useWords();
  const { plan, errors } = editing;
  if (errors.length > 0) {
    return (
      <>
        <strong>{t.asText.wrong}</strong>
        <ul className="differences">
          {errors.map(({ line, reason }) => (
            <li key={line}>
              <Button look="quiet" onClick={() => goTo(line)}>
                {t.asText.line(line)}
              </Button>
              <div role="alert">{t.say(reason)}</div>
            </li>
          ))}
        </ul>
      </>
    );
  }
  return plan ? <Differences goTo={goTo} plan={plan} /> : <Notation />;
}

function Differences({ plan, goTo }: { plan: Plan; goTo: GoTo }) {
  const t = useWords();
  const { differences } = plan;
  if (differences.length === 0) return <strong>{t.asText.same}</strong>;
  const counts = CHANGES.flatMap((it) => (plan[it] > 0 ? t.asText[it](plan[it]) : []));
  return (
    <>
      <strong>{t.list(counts)}</strong>
      <ul className="differences">
        {differences.map((it) => (
          <li key={`${it.line ?? ""}/${it.row ?? ""}`}>
            <span className="note">
              {t.list(changesOf(it).map((mark) => t.asText.marks[mark]))}
            </span>
            {it.line !== undefined && (
              <>
                {" "}
                <Button look="quiet" onClick={() => goTo(it.line!)}>
                  {t.asText.line(it.line)}
                </Button>
              </>
            )}
            <Sides difference={it} />
          </li>
        ))}
      </ul>
      {differences.length >= MAX_DIFFERENCES && (
        <p className="note">{t.asText.first(MAX_DIFFERENCES)}</p>
      )}
    </>
  );
}

function Sides({ difference }: { difference: Difference }) {
  const { before, after } = sidesOf(useWords(), difference);
  return (
    <>
      {before !== null && (
        <div>
          <del>{before}</del>
        </div>
      )}
      {after !== null && (
        <div>
          <ins>{after}</ins>
        </div>
      )}
    </>
  );
}

function Notation() {
  const { asText } = useWords();
  return (
    <>
      <dl>
        <dt>{asText.named}</dt>
        <dd className="note">{asText.namedNote}</dd>
        <dt>{asText.unnamed}</dt>
        <dd className="note">{asText.unnamedNote}</dd>
        <dt>{asText.next}</dt>
        <dd className="note">{asText.nextNote}</dd>
        <dt>{asText.section}</dt>
        <dd className="note">{asText.sectionNote}</dd>
      </dl>
      <p className="note">{asText.keeps}</p>
    </>
  );
}

import {
  kindOf,
  markNotes,
  partsAround,
  type ChosenNotes,
  type Note,
  type Workspace,
} from "@viiiv/client";
import { useWords } from "@viiiv/i18n";

import { Button, CloseButton } from "../ui/Button";

type Reviewed = Pick<Workspace, "accept" | "dismiss">;

// Lies behind the field of a row, as what is looked for does.
export const NoteMarks = ({ text, notes }: { text: string; notes: readonly Note[] }) => (
  <span aria-hidden className="found noted">
    {markNotes(text, notes).map(({ text: part, kinds }, at) => (
      // The parts have nothing but their place.
      // oxlint-disable-next-line react/no-array-index-key
      <span className={kinds.join(" ") || undefined} key={at}>
        {part}
      </span>
    ))}
  </span>
);

// What the row would be, or the part that an Issue is about.
export function NoteText({
  text,
  note,
  shorten = (before) => before,
}: {
  text: string;
  note: Note;
  shorten?: (before: string) => string;
}) {
  const { before, part, after } = partsAround(text, note);
  const isRemoval = note.replacement === "";
  return (
    <span>
      {shorten(before)}
      {isRemoval ? <del>{part}</del> : <strong>{note.replacement ?? part}</strong>}
      {after}
    </span>
  );
}

export function NoteButtons({
  row,
  note,
  workspace: { accept, dismiss },
  isOnline = true,
  before,
}: {
  row: number;
  note: Note;
  workspace: Reviewed;
  isOnline?: boolean;
  // Runs before the note goes away.
  before?: () => void;
}) {
  const t = useWords();
  const send = (review: (chosen: ChosenNotes) => Promise<boolean>) => () => {
    before?.();
    void review({ type: "one", row, id: note.id });
  };
  return (
    <span className="end">
      {kindOf(note) === "suggestion" && (
        <Button disabled={!isOnline} onClick={send(accept)}>
          {t.notes.accept}
        </Button>
      )}
      <CloseButton disabled={!isOnline} label={t.notes.dismiss} onClick={send(dismiss)} />
    </span>
  );
}

// Lies over the rows below, so none of them moves while a person goes through the lines.
export const NoteCard = ({
  id,
  text,
  notes,
  workspace,
}: {
  id: number;
  text: string;
  notes: readonly Note[];
  workspace: Workspace;
}) => {
  const t = useWords();
  return (
    <ul aria-label={t.notes.ofRow(id)} className="note-card">
      {notes.map((note) => (
        <li key={note.id}>
          <span className="grow">
            {note.replacement !== undefined && <NoteText note={note} text={text} />}
            <span className={note.replacement === undefined ? undefined : "note"}>
              {t.say(note.message)}
            </span>
          </span>
          <NoteButtons
            // The person goes on in the line, since the button does not stay.
            before={() =>
              document.querySelector<HTMLElement>(`[data-row="${id}"] .text > input`)?.focus()
            }
            note={note}
            row={id}
            workspace={workspace}
          />
        </li>
      ))}
    </ul>
  );
};

import { isConflict, textSlot, usePeople, useSlot, type Row, type Workspace } from "@viiiv/client";
import { useWords } from "@viiiv/i18n";

import { Button } from "../ui/Button";

export function useIsInConflict({ slots }: Workspace, id: number) {
  const slot = useSlot(slots, textSlot(id));
  return slot?.state === "rejected" && isConflict(slot.reason);
}

// Somebody else changed the text while this person did. The row holds theirs, and the field mine.
export function Conflict({ row, workspace }: { row: Row; workspace: Workspace }) {
  const t = useWords();
  const { slots, people } = workspace;
  const key = textSlot(row.id);
  const slot = useSlot(slots, key);
  const other = usePeople(people).find((person) => person.row === row.id);
  if (!slot) return null;
  return (
    <div className="controls conflict" role="alert">
      <strong>{other?.name ?? t.editor.theirs}</strong>
      <span className="grow">{row.text || t.empty}</span>
      <Button onClick={() => slots.discard(key)}>{t.editor.useTheirs}</Button>
      <Button
        onClick={() => {
          slots.input(key, slot.value);
          void slots.commit(key);
        }}
      >
        {t.editor.keepMine}
      </Button>
    </div>
  );
}

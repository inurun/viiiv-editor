import { useQuery } from "@tanstack/react-query";
import {
  outlineAround,
  useRow,
  useSelected,
  useValue,
  useView,
  type Jump,
  type Value,
  type Workspace,
} from "@viiiv/client";
import { useWords } from "@viiiv/i18n";
import { useState } from "react";

import { ErrorText } from "../ui/Notice";
import { Popover } from "../ui/Popover";
import { MatchButton } from "./FindPanel";

const TICKS = 24;
// How many rows it lists above the first visible one, and in all.
const NEARBY = { above: 4, count: 14 };

// Shows where the screen is in the Script. The rows around and all sections open from it.
export function Outline({
  workspace,
  top,
  jump,
}: {
  workspace: Workspace;
  top: Value<number>;
  jump: Jump;
}) {
  const t = useWords();
  const { rows } = workspace;
  const [isOpen, setIsOpen] = useState(false);
  const { ids, start, total } = useView(rows);
  const first = useValue(top);
  const from = Math.max(first - start, 0);
  const shown = ids.slice(from, from + TICKS);
  const rest = total - start - from - shown.length;
  if (total === 0) return null;
  return (
    <Popover
      isOpen={isOpen}
      onOpenChange={setIsOpen}
      side="left"
      title={t.editor.outline}
      trigger={
        <button aria-label={t.editor.outline} className="outline" type="button">
          {shown.map((id) => (
            <Tick id={id} key={id} rows={rows} />
          ))}
          {rest > 0 && <span className="note">{t.count(rest)}</span>}
        </button>
      }
    >
      <Entries
        first={Math.max(from - NEARBY.above, 0)}
        jump={(match) => {
          setIsOpen(false);
          jump(match);
        }}
        workspace={workspace}
      />
    </Popover>
  );
}

function Tick({ id, rows }: { id: number; rows: Workspace["rows"] }) {
  const row = useRow(rows, id);
  return <i className={row?.notes ? `${row.kind} noted` : row?.kind} />;
}

function Entries({
  workspace: { at, rows, selection, outline },
  first,
  jump,
}: {
  workspace: Workspace;
  first: number;
  jump: Jump;
}) {
  const t = useWords();
  useView(rows);
  const selected = useSelected(selection);
  const { data: sections = [], error } = useQuery({
    queryKey: ["outline", at.projectId, at.scriptId],
    queryFn: outline,
    // Asked each time that it opens.
    gcTime: 0,
  });
  const { above, below, entries } = outlineAround(rows, sections, { first, count: NEARBY.count });
  return (
    <>
      <ErrorText error={error} />
      {above > 0 && <p className="note">{t.editor.above(above)}</p>}
      <ul className="matches">
        {entries.map(({ isSection, ...match }) => (
          <li
            aria-current={match.id === selected ? "true" : undefined}
            className={isSection ? "section" : undefined}
            key={match.id}
          >
            <MatchButton jump={jump} match={match} />
          </li>
        ))}
      </ul>
      {below > 0 && <p className="note">{t.editor.below(below)}</p>}
    </>
  );
}

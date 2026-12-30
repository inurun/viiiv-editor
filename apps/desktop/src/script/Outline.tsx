import { useQuery } from "@tanstack/react-query";
import { useRow, useSelected, useValue, useView, type Value, type Workspace } from "@viiiv/client";
import { useWords } from "@viiiv/i18n";
import { useState } from "react";

import type { Match } from "../ipc";
import type { Session } from "../session";
import { ErrorText } from "../ui/Notice";
import { Popover } from "../ui/Popover";
import type { Jump } from "./find";
import { MatchButton } from "./FindPanel";

const TICKS = 24;
// How many rows it lists above the first visible one, and in all.
const NEARBY = { above: 4, count: 14 };

// Shows where the screen is in the Script. The rows around and all sections open from it.
export function Outline({
  workspace,
  session,
  top,
  jump,
}: {
  workspace: Workspace;
  session: Session | null;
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
        session={session}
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
  workspace: { at, rows, selection },
  session,
  first,
  jump,
}: {
  workspace: Workspace;
  session: Session | null;
  first: number;
  jump: Jump;
}) {
  const t = useWords();
  const { ids, start, total } = useView(rows);
  const selected = useSelected(selection);
  const { data: sections = [], error } = useQuery({
    queryKey: ["outline", at.projectId, at.scriptId],
    queryFn: () => session?.outline() ?? [],
    // Asked each time that it opens.
    gcTime: 0,
  });
  const nearby = ids.slice(first, first + NEARBY.count).map((id, offset) => ({
    index: start + first + offset,
    id,
    text: rows.get(id)?.text ?? "",
  }));
  const from = start + first;
  const to = from + nearby.length;
  const isSection = (id: number) =>
    rows.get(id)?.kind === "section" || sections.some((section) => section.id === id);
  const list = (matches: readonly Match[]) =>
    matches.map((match) => (
      <li
        aria-current={match.id === selected ? "true" : undefined}
        className={isSection(match.id) ? "section" : undefined}
        key={match.id}
      >
        <MatchButton jump={jump} match={match} />
      </li>
    ));
  return (
    <>
      <ErrorText error={error} />
      {from > 0 && <p className="note">{t.editor.above(from)}</p>}
      <ul className="matches">
        {list(sections.filter(({ index }) => index < from))}
        {list(nearby)}
        {list(sections.filter(({ index }) => index >= to))}
      </ul>
      {total > to && <p className="note">{t.editor.below(total - to)}</p>}
    </>
  );
}

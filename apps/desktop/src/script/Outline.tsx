import { useQuery } from "@tanstack/react-query";
import { useValue, useView, type Value, type Workspace } from "@viiiv/client";
import { useState } from "react";

import type { Session } from "../session";
import { EmptyState, ErrorText } from "../ui/Notice";
import { Popover } from "../ui/Popover";
import type { Jump } from "./find";
import { MatchButton } from "./FindPanel";

const TICKS = 24;

// Shows where the screen is in the Script. The sections open from it.
export function Outline({
  workspace: { rows },
  session,
  top,
  jump,
}: {
  workspace: Workspace;
  session: Session | null;
  top: Value<number>;
  jump: Jump;
}) {
  const [isOpen, setIsOpen] = useState(false);
  const { ids, start, total } = useView(rows);
  const first = useValue(top);
  const from = Math.max(first - start, 0);
  const shown = ids.slice(from, from + TICKS);
  const rest = total - start - from - shown.length;
  const ticks = (
    <>
      {shown.map((id) => (
        <i className={rows.get(id)?.kind} key={id} />
      ))}
      {rest > 0 && <span className="note">{rest}</span>}
    </>
  );
  if (total === 0) return null;
  if (!session) return <div className="outline">{ticks}</div>;
  return (
    <Popover
      isOpen={isOpen}
      onOpenChange={setIsOpen}
      side="left"
      title="目次"
      trigger={
        <button aria-label="目次" className="outline" type="button">
          {ticks}
        </button>
      }
    >
      <Sections
        jump={(match) => {
          setIsOpen(false);
          jump(match);
        }}
        session={session}
      />
    </Popover>
  );
}

function Sections({ session: { at, outline }, jump }: { session: Session; jump: Jump }) {
  const { data, error } = useQuery({
    queryKey: ["outline", at.projectId, at.scriptId],
    queryFn: outline,
    // Asked each time that it opens.
    gcTime: 0,
  });
  if (error) return <ErrorText error={error} />;
  if (!data) return null;
  if (data.length === 0) return <EmptyState title="区切りはまだありません" />;
  return (
    <ul className="matches">
      {data.map((match) => (
        <li key={match.id}>
          <MatchButton jump={jump} match={match} />
        </li>
      ))}
    </ul>
  );
}

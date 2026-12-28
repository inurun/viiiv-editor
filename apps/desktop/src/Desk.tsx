import { ROLES, usePeople, useSelected, useValue, useView, type Workspace } from "@viiiv/client";
import { useRef, useState, type ReactNode } from "react";

import type { Match } from "./ipc";
import { PanelView } from "./PanelView";
import { ROW_HEIGHT, RowList } from "./RowList";
import type { Session } from "./session";

type Local = Pick<Session, "search" | "flush">;

// The open Script next to the settings, which are there without one too.
export function Desk({
  workspace,
  session,
  isOnline,
  children,
}: {
  workspace: Workspace | null;
  // Only a Script of this PC can be searched.
  session: Local | null;
  isOnline: boolean;
  children: ReactNode;
}) {
  const list = useRef<HTMLDivElement>(null);
  function jump(index: number) {
    if (list.current) list.current.scrollTop = index * ROW_HEIGHT;
  }
  const key = workspace && `${workspace.at.projectId}/${workspace.at.scriptId}`;
  return (
    <>
      {workspace && (
        <Toolbar
          isOnline={isOnline}
          key={key}
          jump={jump}
          session={session}
          workspace={workspace}
        />
      )}
      <div className="desk">
        {workspace ? (
          <RowList isOnline={isOnline} key={key} ref={list} workspace={workspace} />
        ) : (
          <div className="rows" />
        )}
        <aside>
          {children}
          {workspace && <PanelView isOnline={isOnline} key={key} workspace={workspace} />}
        </aside>
      </div>
    </>
  );
}

function Toolbar({
  workspace,
  session,
  isOnline,
  jump,
}: {
  workspace: Workspace;
  session: Local | null;
  isOnline: boolean;
  jump: (index: number) => void;
}) {
  const { insert, remove, undo, redo } = workspace;
  const selected = useSelected(workspace.selection);
  const waiting = useValue(workspace.waiting);
  const error = useValue(workspace.error);
  const { total } = useView(workspace.rows);
  return (
    <>
      <div className="toolbar">
        <button disabled={!isOnline} onClick={() => insert(selected, "line")} type="button">
          行を追加
        </button>
        <button
          disabled={!isOnline || selected === null}
          onClick={() => selected !== null && remove(selected)}
          type="button"
        >
          削除
        </button>
        <button disabled={!isOnline} onClick={undo} type="button">
          元に戻す
        </button>
        <button disabled={!isOnline} onClick={redo} type="button">
          やり直す
        </button>
        {session && (
          <button onClick={session.flush} type="button">
            書き戻す
          </button>
        )}
        <span>{total} 行</span>
        <span aria-label={waiting > 0 ? "保存中" : "保存済み"} role="status">
          {waiting > 0 ? "…" : "✓"}
        </span>
        <Everybody workspace={workspace} />
      </div>
      {error && <p role="alert">{error}</p>}
      {session && <Search jump={jump} search={session.search} select={workspace.select} />}
    </>
  );
}

function Everybody({ workspace }: { workspace: Workspace }) {
  const people = usePeople(workspace.people);
  if (people.length === 0) return null;
  return (
    <ul aria-label="この Script を開いている人" className="people">
      {people.map(({ id, name, role }) => (
        <li className="person" key={id}>
          {name}（{ROLES[role]}）
        </li>
      ))}
    </ul>
  );
}

function Search({
  search,
  select,
  jump,
}: {
  search: Local["search"];
  select: Workspace["select"];
  jump: (index: number) => void;
}) {
  const [query, setQuery] = useState("");
  const [matches, setMatches] = useState<Match[]>([]);
  const [error, setError] = useState("");

  return (
    <>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          setError("");
          search(query).then(setMatches, (reason) => setError(String(reason)));
        }}
        role="search"
      >
        <input
          aria-label="検索"
          onChange={(event) => setQuery(event.target.value)}
          placeholder="検索"
          value={query}
        />
        <button type="submit">検索</button>
      </form>
      {error && <p role="alert">{error}</p>}
      <ul className="matches">
        {matches.map((match) => (
          <li key={match.id}>
            <button
              onClick={() => {
                jump(match.index);
                select(match.id);
              }}
              type="button"
            >
              {match.id}: {match.text}
            </button>
          </li>
        ))}
      </ul>
    </>
  );
}

import { useRow, useSelected, useView } from "@viiiv/client";
import { accentTree, buildTree, type Slots } from "@viiiv/ui-tree";
import { useMemo, useRef, useState } from "react";

import { ipc, type Match, type Row } from "./ipc";
import { ROW_HEIGHT, RowList } from "./RowList";
import { TreeView } from "./TreeView";
import { useScript, type Session } from "./useScript";

export function App() {
  const script = useScript();
  const { error, opened, open, run, show, select, range } = script;
  const [dir, setDir] = useState("");
  const [query, setQuery] = useState("");
  const [matches, setMatches] = useState<Match[]>([]);
  const list = useRef<HTMLDivElement>(null);

  function jump({ index, id }: Match) {
    if (list.current) list.current.scrollTop = index * ROW_HEIGHT;
    select(id);
  }

  return (
    <main>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          setMatches([]);
          void open(dir);
        }}
      >
        <input
          onChange={(event) => setDir(event.target.value)}
          placeholder="Script のフォルダ（空欄なら既定）"
          value={dir}
        />
        <button type="submit">開く</button>
      </form>
      {opened && (
        <>
          <Toolbar run={run} session={opened} />
          <form
            onSubmit={(event) => {
              event.preventDefault();
              void run(async () => setMatches(await ipc.search(query)));
            }}
          >
            <input
              onChange={(event) => setQuery(event.target.value)}
              placeholder="検索"
              value={query}
            />
            <button type="submit">検索</button>
          </form>
          <ul className="matches">
            {matches.map((match) => (
              <li key={match.id}>
                <button onClick={() => jump(match)} type="button">
                  {match.id}: {match.text}
                </button>
              </li>
            ))}
          </ul>
        </>
      )}
      {error && <p role="alert">{error}</p>}
      {opened && (
        <RowList
          key={opened.generation}
          range={range}
          ref={list}
          rows={opened.rows}
          select={select}
          selection={opened.selection}
          show={show}
          slots={opened.slots}
        />
      )}
      {opened && <Panel session={opened} />}
    </main>
  );
}

function useSelectedRow({ rows, selection }: Session) {
  return useRow(rows, useSelected(selection));
}

function Toolbar({ session, run }: { session: Session; run: ReturnType<typeof useScript>["run"] }) {
  const selected = useSelectedRow(session);
  const { total } = useView(session.rows);
  return (
    <div>
      <button
        onClick={() => run(() => ipc.insertRow(selected?.id ?? null, "line", ""))}
        type="button"
      >
        行を追加
      </button>
      <button
        disabled={!selected}
        onClick={() => selected && run(() => ipc.deleteRow(selected.id))}
        type="button"
      >
        削除
      </button>
      <button onClick={() => run(ipc.undo)} type="button">
        元に戻す
      </button>
      <button onClick={() => run(ipc.redo)} type="button">
        やり直す
      </button>
      <button onClick={() => run(ipc.flush)} type="button">
        書き戻す
      </button>
      {total} 行
    </div>
  );
}

function Panel({ session }: { session: Session }) {
  const row = useSelectedRow(session);
  return row ? <RowPanel row={row} slots={session.slots} /> : null;
}

function RowPanel({ row, slots }: { row: Row; slots: Slots }) {
  const tree = useMemo(
    () =>
      buildTree(
        accentTree({
          id: row.id,
          text: row.text,
          pitch: row.pitch ?? undefined,
          speed: row.speed ?? undefined,
        }),
      ),
    [row],
  );

  function act() {
    slots.input(`pitch:${row.id}`, null);
    slots.input(`speed:${row.id}`, null);
    void slots.commit(`pitch:${row.id}`);
    void slots.commit(`speed:${row.id}`);
  }

  return <TreeView act={act} slots={slots} tree={tree} />;
}

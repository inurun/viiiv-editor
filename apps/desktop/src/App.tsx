import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { useSelected, useView } from "@viiiv/client";
import { useRef, useState } from "react";

import { AccountSettings } from "./AccountSettings";
import { ipc, type Match } from "./ipc";
import { PanelView } from "./PanelView";
import { RemoteSettings } from "./RemoteSettings";
import { ROW_HEIGHT, RowList } from "./RowList";
import type { Session } from "./session";
import { StoreView } from "./StoreView";
import { useScript } from "./useScript";

// The Host is on this PC and tells about every change, so nothing goes stale or offline.
const queries = new QueryClient({
  defaultOptions: {
    queries: { networkMode: "always", retry: false, staleTime: Infinity },
    mutations: { networkMode: "always" },
  },
});

export function App() {
  const { error, opened, open, run } = useScript();
  const [dir, setDir] = useState("");
  const [query, setQuery] = useState("");
  const [matches, setMatches] = useState<Match[]>([]);
  const list = useRef<HTMLDivElement>(null);

  function jump({ index, id }: Match) {
    if (list.current) list.current.scrollTop = index * ROW_HEIGHT;
    opened?.select(id);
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
      <div className="desk">
        {opened && <RowList key={opened.generation} ref={list} session={opened} />}
        <QueryClientProvider client={queries}>
          <aside>
            <AccountSettings />
            <RemoteSettings />
            <StoreView />
            {opened && <PanelView key={opened.generation} session={opened} />}
          </aside>
        </QueryClientProvider>
      </div>
    </main>
  );
}

function Toolbar({ session, run }: { session: Session; run: ReturnType<typeof useScript>["run"] }) {
  const selected = useSelected(session.selection);
  const { total } = useView(session.rows);
  return (
    <div>
      <button onClick={() => run(() => ipc.insertRow(selected, "line", ""))} type="button">
        行を追加
      </button>
      <button
        disabled={selected === null}
        onClick={() =>
          selected !== null && run(() => ipc.deleteRow(selected, session.seen(selected)))
        }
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

import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { readPairingCode } from "@viiiv/remote";

import { ipc } from "./ipc";

const JOINED = ["joined"];

const random = (length: number) => crypto.getRandomValues(new Uint8Array(length));

export function JoinSettings() {
  const queries = useQueryClient();
  const { data: hosts = [] } = useQuery({ queryKey: JOINED, queryFn: ipc.joinedHosts });
  const change = useMutation({
    mutationFn: (run: () => Promise<void>) => run(),
    onSettled: () => queries.invalidateQueries({ queryKey: JOINED }),
  });

  function join(form: HTMLFormElement) {
    const data = new FormData(form);
    const input = (name: string) => String(data.get(name)).trim();
    change.mutate(async () => {
      const pairing = readPairingCode(input("code"), random);
      const [name, me] = [input("name") || "別の PC", input("me") || "PC"];
      await ipc.joinHost({ id: pairing.room, name, me, pairing, last: null });
      form.reset();
    });
  }

  return (
    // Another window may have changed the list.
    <details onToggle={() => void queries.invalidateQueries({ queryKey: JOINED })}>
      <summary>別の PC に参加</summary>
      <form
        className="fields"
        onSubmit={(event) => {
          event.preventDefault();
          join(event.currentTarget);
        }}
      >
        <label>
          招待コード
          <input autoComplete="off" name="code" placeholder="viiiv1:…" required />
        </label>
        <label>
          相手の PC の呼び名
          <input name="name" placeholder="別の PC" />
        </label>
        <label>
          相手に見せる自分の名前
          <input maxLength={50} name="me" placeholder="PC" />
        </label>
        <button disabled={change.isPending} type="submit">
          参加
        </button>
      </form>
      {change.error && (
        <p role="alert">
          {change.error instanceof Error ? change.error.message : String(change.error)}
        </p>
      )}
      {hosts.length > 0 && (
        <ul aria-label="参加した PC">
          {hosts.map(({ id, name }) => (
            <li key={id}>
              {name}
              <button onClick={() => change.mutate(() => ipc.openJoined(id))} type="button">
                開く
              </button>
              <button
                onClick={() => change.mutate(() => ipc.forgetJoined(id))}
                title="この PC の鍵を消します。もう一度参加するには新しい招待コードが必要です。"
                type="button"
              >
                鍵を消す
              </button>
            </li>
          ))}
        </ul>
      )}
    </details>
  );
}

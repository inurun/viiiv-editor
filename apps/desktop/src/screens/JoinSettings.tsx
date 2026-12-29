import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { readPairingCode } from "@viiiv/remote";

import { ipc } from "../ipc";
import { Button } from "../ui/Button";
import { Confirm } from "../ui/Dialog";
import { TextField } from "../ui/Field";
import { ErrorText } from "../ui/Notice";

const JOINED = ["joined"];

const random = (length: number) => crypto.getRandomValues(new Uint8Array(length));

function useChange() {
  const queries = useQueryClient();
  return useMutation({
    mutationFn: (run: () => Promise<void>) => run(),
    onSettled: () => queries.invalidateQueries({ queryKey: JOINED }),
  });
}

export function JoinForm({ onJoined }: { onJoined: () => void }) {
  const change = useChange();

  function join(form: HTMLFormElement) {
    const data = new FormData(form);
    const input = (name: string) => String(data.get(name)).trim();
    change.mutate(async () => {
      const pairing = readPairingCode(input("code"), random);
      const [name, me] = [input("name") || "別の PC", input("me") || "PC"];
      await ipc.joinHost({ id: pairing.room, name, me, pairing, last: null });
      onJoined();
    });
  }

  return (
    <form
      onSubmit={(event) => {
        event.preventDefault();
        join(event.currentTarget);
      }}
    >
      <TextField label="招待コード" name="code" placeholder="viiiv1:…" required />
      <TextField label="相手の PC の呼び名" name="name" placeholder="別の PC" />
      <TextField label="相手に見せる自分の名前" maxLength={50} name="me" placeholder="PC" />
      <ErrorText error={change.error} />
      <div className="actions">
        <Button disabled={change.isPending} look="strong" type="submit">
          参加
        </Button>
      </div>
    </form>
  );
}

export function JoinedHosts() {
  const change = useChange();
  const { data: hosts = [] } = useQuery({
    queryKey: JOINED,
    queryFn: ipc.joinedHosts,
    // Another window may have changed the list.
    refetchOnMount: "always",
  });
  if (hosts.length === 0) return null;
  return (
    <section aria-label="ほかの PC">
      <h2>ほかの PC</h2>
      <ErrorText error={change.error} />
      <ul aria-label="参加した PC" className="box">
        {hosts.map(({ id, name }) => (
          <li key={id}>
            <Button
              className="grow"
              look="quiet"
              onClick={() => change.mutate(() => ipc.openJoined(id))}
            >
              <strong>{name}</strong>
            </Button>
            <Confirm
              isIcon
              label="鍵を消す"
              note="この PC の鍵を消します。もう一度参加するには新しい招待コードが必要です。"
              run={() => change.mutate(() => ipc.forgetJoined(id))}
            />
          </li>
        ))}
      </ul>
    </section>
  );
}

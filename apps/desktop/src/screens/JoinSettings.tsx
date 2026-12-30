import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useWords } from "@viiiv/i18n";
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
  const t = useWords();
  const change = useChange();

  function join(form: HTMLFormElement) {
    const data = new FormData(form);
    const input = (name: string) => String(data.get(name)).trim();
    change.mutate(async () => {
      const pairing = readPairingCode(input("code"), random);
      const [name, me] = [input("name") || t.join.anotherPc, input("me") || "PC"];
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
      <TextField label={t.join.code} name="code" placeholder="viiiv1:…" required />
      <TextField label={t.join.pcName} name="name" placeholder={t.join.anotherPc} />
      <TextField label={t.join.yourName} maxLength={50} name="me" placeholder="PC" />
      <ErrorText error={change.error} />
      <div className="actions">
        <Button disabled={change.isPending} look="strong" type="submit">
          {t.join.submit}
        </Button>
      </div>
    </form>
  );
}

export function JoinedHosts() {
  const t = useWords();
  const change = useChange();
  const { data: hosts = [] } = useQuery({
    queryKey: JOINED,
    queryFn: ipc.joinedHosts,
    // Another window may have changed the list.
    refetchOnMount: "always",
  });
  if (hosts.length === 0) return null;
  return (
    <section aria-label={t.join.otherPcs}>
      <h2>{t.join.otherPcs}</h2>
      <ErrorText error={change.error} />
      <ul aria-label={t.join.joinedPcs} className="box">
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
              label={t.remove}
              note={t.join.removeNote}
              run={() => change.mutate(() => ipc.forgetJoined(id))}
            />
          </li>
        ))}
      </ul>
    </section>
  );
}

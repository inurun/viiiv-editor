import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { encode } from "uqr";

import { describeGrant, EVERYTHING, GrantForm } from "./GrantForm";
import { ipc, OFFICIAL_RELAY, type Grant, type Project, type Remote } from "./ipc";

const REMOTE = ["remote"];

const LINKS = {
  off: "切",
  connecting: "接続中…",
  online: "接続済み",
  signedOut: "ログインが必要です",
  failed: "接続できません",
};

export function RemoteSettings({ projects }: { projects: readonly Project[] }) {
  const queries = useQueryClient();
  const { data: remote } = useQuery({
    queryKey: REMOTE,
    queryFn: ipc.remote,
    // Nothing tells that the code has expired.
    refetchInterval({ state }) {
      const offer = state.data?.offer;
      return offer ? (offer.seconds + 1) * 1_000 : false;
    },
  });

  useEffect(() => {
    void ipc.watchRemote(() => void queries.invalidateQueries({ queryKey: REMOTE }));
  }, [queries]);

  const change = useMutation({ mutationFn: (run: () => Promise<void>) => run() });
  if (!remote) return null;
  const { relay, link, devices, offer } = remote;
  const isOfficial = relay === OFFICIAL_RELAY;

  return (
    <details>
      <summary>端末と招待（Relay：{LINKS[link.state]}）</summary>
      <form
        // An uncontrolled field shows the address that the Host made of the input.
        key={relay}
        onSubmit={(event) => {
          event.preventDefault();
          const input = String(new FormData(event.currentTarget).get("relay")).trim();
          change.mutate(() => ipc.setRelay(input === "" ? null : input));
        }}
      >
        <label>
          Relay
          <input
            defaultValue={isOfficial ? "" : (relay ?? "")}
            name="relay"
            placeholder="wss://…（空欄なら切）"
          />
        </label>
        <button type="submit">変更</button>
      </form>
      {isOfficial ? (
        <p>公式 Relay を使っています。</p>
      ) : (
        <button onClick={() => change.mutate(() => ipc.setRelay(OFFICIAL_RELAY))} type="button">
          公式 Relay を使う
        </button>
      )}
      {link.state === "signedOut" && (
        <p role="alert">
          公式 Relay を使うには、アカウントにログインしてください。自前の Relay
          はログインなしで使えます。
        </p>
      )}
      {devices.length > 0 && <p>Relay を変えたら、各端末をもう一度 Pairing してください。</p>}
      {link.state === "failed" && <p role="alert">{link.reason}</p>}
      {offer ? (
        <Offer cancel={() => change.mutate(ipc.cancelPairing)} offer={offer} projects={projects} />
      ) : (
        <GrantForm
          initial={EVERYTHING}
          isDisabled={link.state !== "online"}
          label="招待コードを作る"
          projects={projects}
          submit={(grant) => change.mutate(() => ipc.offerPairing(grant))}
        />
      )}
      {change.error && <p role="alert">{String(change.error)}</p>}
      <Devices
        devices={devices}
        projects={projects}
        revoke={(id) => change.mutate(() => ipc.revokeDevice(id))}
        setGrant={(id, grant) => change.mutate(() => ipc.setGrant(id, grant))}
      />
    </details>
  );
}

function Offer({
  offer,
  projects,
  cancel,
}: {
  offer: NonNullable<Remote["offer"]>;
  projects: readonly Project[];
  cancel: () => void;
}) {
  const { code } = offer;
  const copy = useMutation({ mutationFn: () => navigator.clipboard.writeText(code) });
  return (
    <section>
      <p>
        Mobile で読み取るか、別の PC の「別の PC に参加」に貼り付けてください。5 分間、1
        台だけに使えます。
      </p>
      <p>{describeGrant(offer, projects)}</p>
      <QrCode text={code} />
      <input
        aria-label="Pairing コード"
        onFocus={(event) => event.target.select()}
        readOnly
        value={code}
      />
      <button onClick={() => copy.mutate()} type="button">
        {copy.isSuccess ? "コピーしました" : "コードをコピー"}
      </button>
      <button onClick={cancel} type="button">
        やめる
      </button>
      {copy.error && <p role="alert">{String(copy.error)}</p>}
    </section>
  );
}

function QrCode({ text }: { text: string }) {
  const { data, size } = encode(text, { border: 4 });
  const path = data.flatMap((row, y) =>
    row.map((isDark, x) => (isDark ? `M${x} ${y}h1v1h-1z` : "")),
  );
  return (
    <svg
      aria-label="Pairing の QR コード"
      className="qr"
      role="img"
      viewBox={`0 0 ${size} ${size}`}
    >
      <path d={path.join("")} />
    </svg>
  );
}

type DevicesProps = {
  devices: Remote["devices"];
  projects: readonly Project[];
  revoke: (id: string) => void;
  setGrant: (id: string, grant: Grant) => void;
};

function Devices({ devices, projects, revoke, setGrant }: DevicesProps) {
  const [edited, setEdited] = useState<string | null>(null);
  if (devices.length === 0) return <p>Pairing した端末はありません。</p>;
  return (
    <ul aria-label="Pairing した端末">
      {devices.map((device) => {
        const { id, name, isConnected } = device;
        const isEdited = edited === id;
        return (
          <li key={id}>
            {name}（{isConnected ? "接続中" : "未接続"}・{describeGrant(device, projects)}）
            <button
              aria-expanded={isEdited}
              onClick={() => setEdited(isEdited ? null : id)}
              type="button"
            >
              権限
            </button>
            <button onClick={() => revoke(id)} type="button">
              解除
            </button>
            {isEdited && (
              <GrantForm
                initial={device}
                label="権限を変更"
                projects={projects}
                submit={(grant) => {
                  setGrant(id, grant);
                  setEdited(null);
                }}
              />
            )}
          </li>
        );
      })}
    </ul>
  );
}

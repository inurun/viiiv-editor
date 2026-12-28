import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect } from "react";
import { encode } from "uqr";

import { ipc, OFFICIAL_RELAY, type Remote } from "./ipc";

const REMOTE = ["remote"];

const LINKS = {
  off: "切",
  connecting: "接続中…",
  online: "接続済み",
  signedOut: "ログインが必要です",
  failed: "接続できません",
};

export function RemoteSettings() {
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
      <summary>Mobile（Relay：{LINKS[link.state]}）</summary>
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
        <Offer code={offer.code} cancel={() => change.mutate(ipc.cancelPairing)} />
      ) : (
        <button
          disabled={link.state !== "online"}
          onClick={() => change.mutate(ipc.offerPairing)}
          type="button"
        >
          端末を Pairing する
        </button>
      )}
      {change.error && <p role="alert">{String(change.error)}</p>}
      <Devices devices={devices} revoke={(id) => change.mutate(() => ipc.revokeDevice(id))} />
    </details>
  );
}

function Offer({ code, cancel }: { code: string; cancel: () => void }) {
  const copy = useMutation({ mutationFn: () => navigator.clipboard.writeText(code) });
  return (
    <section>
      <p>Mobile で読み取るか、コードを貼り付けてください。5 分間、1 台だけに使えます。</p>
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

function Devices({ devices, revoke }: Pick<Remote, "devices"> & { revoke: (id: string) => void }) {
  if (devices.length === 0) return <p>Pairing した端末はありません。</p>;
  return (
    <ul aria-label="Pairing した端末">
      {devices.map(({ id, name, isConnected }) => (
        <li key={id}>
          {name}（{isConnected ? "接続中" : "未接続"}）
          <button onClick={() => revoke(id)} type="button">
            解除
          </button>
        </li>
      ))}
    </ul>
  );
}

import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { encode } from "uqr";

import { describeGrant, GrantForm } from "./GrantForm";
import { ipc, OFFICIAL_RELAY, type Grant, type Project, type Remote } from "../ipc";
import { Button } from "../ui/Button";
import { Confirm, Dialog } from "../ui/Dialog";
import { TextField } from "../ui/Field";
import { ErrorText } from "../ui/Notice";

const REMOTE = ["remote"];

const LINKS = {
  off: "切",
  connecting: "接続中…",
  online: "接続済み",
  signedOut: "ログインが必要です",
  failed: "接続できません",
};

function useRemote() {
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
  return { remote, change };
}

type ShareProps = {
  projects: readonly Project[];
  // What an invitation shares unless the person says otherwise.
  suggested?: Grant;
  openRelay: () => void;
};

export function ShareButton(props: ShareProps) {
  const [isOpen, setIsOpen] = useState(false);
  return (
    <Dialog isOpen={isOpen} onOpenChange={setIsOpen} title="共有" trigger={<Button>Share</Button>}>
      <Share
        {...props}
        openRelay={() => {
          setIsOpen(false);
          props.openRelay();
        }}
      />
    </Dialog>
  );
}

export function Share({ projects, suggested, openRelay }: ShareProps) {
  const { remote, change } = useRemote();
  if (!remote) return null;
  const { link, offer } = remote;
  const isOnline = link.state === "online";
  return (
    <section aria-label="招待">
      {offer ? (
        <Offer cancel={() => change.mutate(ipc.cancelPairing)} offer={offer} projects={projects} />
      ) : (
        <>
          {!isOnline && (
            <div className="warning">
              <p>招待するには、Relay への接続が必要です。</p>
              <Button onClick={openRelay}>Relay を設定</Button>
            </div>
          )}
          <GrantForm
            initial={suggested}
            isDisabled={!isOnline}
            label="招待コードを作る"
            projects={projects}
            submit={(grant) => change.mutate(() => ipc.offerPairing(grant))}
          />
        </>
      )}
      <ErrorText error={change.error} />
    </section>
  );
}

export function DeviceSettings(props: ShareProps) {
  const { projects } = props;
  const { remote, change } = useRemote();
  if (!remote) return null;
  return (
    <section aria-label="端末">
      <div className="title">
        <h2>端末</h2>
        <ShareButton {...props} />
      </div>
      <Devices
        devices={remote.devices}
        projects={projects}
        revoke={(id) => change.mutate(() => ipc.revokeDevice(id))}
        setGrant={(id, grant) => change.mutate(() => ipc.setGrant(id, grant))}
      />
      <ErrorText error={change.error} />
    </section>
  );
}

export function RelaySettings() {
  const { remote, change } = useRemote();
  if (!remote) return null;
  const { relay, link, devices } = remote;
  const isOfficial = relay === OFFICIAL_RELAY;
  return (
    <section aria-label="Relay">
      <h2>Relay：{LINKS[link.state]}</h2>
      <form
        // An uncontrolled field shows the address that the Host made of the input.
        key={relay}
        onSubmit={(event) => {
          event.preventDefault();
          const input = String(new FormData(event.currentTarget).get("relay")).trim();
          change.mutate(() => ipc.setRelay(input === "" ? null : input));
        }}
      >
        <TextField
          defaultValue={isOfficial ? "" : (relay ?? "")}
          end={<Button type="submit">変更</Button>}
          label="自前の Relay"
          name="relay"
          placeholder="wss://…（空欄なら切）"
        />
      </form>
      {isOfficial ? (
        <p>公式 Relay を使っています。</p>
      ) : (
        <Button onClick={() => change.mutate(() => ipc.setRelay(OFFICIAL_RELAY))}>
          公式 Relay を使う
        </Button>
      )}
      {link.state === "signedOut" && (
        <p role="alert">
          公式 Relay を使うには、アカウントにログインしてください。自前の Relay
          はログインなしで使えます。
        </p>
      )}
      {link.state === "failed" && <ErrorText error={link.reason} />}
      <ErrorText error={change.error} />
      {devices.length > 0 && (
        <p className="note">Relay を変えたら、各端末をもう一度 Pairing してください。</p>
      )}
    </section>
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
    <>
      <p className="note">{describeGrant(offer, projects)}</p>
      <QrCode text={code} />
      <TextField
        end={
          <Button onClick={() => copy.mutate()}>
            {copy.isSuccess ? "コピーしました" : "コードをコピー"}
          </Button>
        }
        label="Pairing コード"
        onFocus={(event) => event.currentTarget.select()}
        readOnly
        value={code}
      />
      <p className="note">
        Mobile で読み取るか、別の PC の「別の PC に参加」に貼り付けてください。5 分間、1
        台だけに使えます。
      </p>
      <ErrorText error={copy.error} />
      <div className="actions">
        <Button onClick={cancel}>やめる</Button>
      </div>
    </>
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

const Devices = ({ devices, projects, revoke, setGrant }: DevicesProps) =>
  devices.length === 0 ? (
    <p className="note">Pairing した端末はありません。</p>
  ) : (
    <ul aria-label="Pairing した端末" className="box">
      {devices.map((device) => (
        <li key={device.id}>
          <span className="grow">
            <strong>{device.name}</strong>{" "}
            <span className="note">
              {device.isConnected ? "接続中" : "未接続"}・{describeGrant(device, projects)}
            </span>
          </span>
          <AccessOfDevice device={device} projects={projects} setGrant={setGrant} />
          <Confirm
            isIcon
            label="解除"
            note={`${device.name} は、新しい招待コードがないと接続できなくなります。`}
            run={() => revoke(device.id)}
          />
        </li>
      ))}
    </ul>
  );

function AccessOfDevice({
  device,
  projects,
  setGrant,
}: Pick<DevicesProps, "projects" | "setGrant"> & { device: Remote["devices"][number] }) {
  const [isOpen, setIsOpen] = useState(false);
  return (
    <Dialog
      isOpen={isOpen}
      onOpenChange={setIsOpen}
      title={`${device.name} の権限`}
      trigger={<Button>権限</Button>}
    >
      <GrantForm
        initial={device}
        label="権限を変更"
        projects={projects}
        submit={(grant) => {
          setGrant(device.id, grant);
          setIsOpen(false);
        }}
      />
    </Dialog>
  );
}

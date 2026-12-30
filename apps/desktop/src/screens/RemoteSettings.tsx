import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useWords } from "@viiiv/i18n";
import { useEffect, useState } from "react";
import { encode } from "uqr";

import { describeGrant, GrantForm } from "./GrantForm";
import { ipc, OFFICIAL_RELAY, type Grant, type Project, type Remote } from "../ipc";
import { Button } from "../ui/Button";
import { Confirm, Dialog } from "../ui/Dialog";
import { TextField } from "../ui/Field";
import { ErrorText } from "../ui/Notice";

const REMOTE = ["remote"];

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
  const t = useWords();
  const [isOpen, setIsOpen] = useState(false);
  return (
    <Dialog
      isOpen={isOpen}
      onOpenChange={setIsOpen}
      title={t.share.title}
      trigger={<Button>{t.share.title}</Button>}
    >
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
  const t = useWords();
  const { remote, change } = useRemote();
  if (!remote) return null;
  const { link, offer } = remote;
  const isOnline = link.state === "online";
  return (
    <section aria-label={t.share.title}>
      {offer ? (
        <Offer
          cancel={() => change.mutate(ipc.cancelPairing)}
          key={offer.code}
          offer={offer}
          projects={projects}
        />
      ) : (
        <>
          {!isOnline && (
            <div className="warning">
              <p>{t.share.needsRelay}</p>
              <Button onClick={openRelay}>{t.share.setUpRelay}</Button>
            </div>
          )}
          <GrantForm
            initial={suggested}
            isDisabled={!isOnline}
            label={t.share.createCode}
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
  const t = useWords();
  const { projects } = props;
  const { remote, change } = useRemote();
  if (!remote) return null;
  return (
    <section aria-label={t.share.devices}>
      <div className="title">
        <h2>{t.share.devices}</h2>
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
  const t = useWords();
  const { remote, change } = useRemote();
  if (!remote) return null;
  const { relay, link, devices } = remote;
  const isOfficial = relay === OFFICIAL_RELAY;
  return (
    <section aria-label={t.relay.title}>
      <h2>{t.relay.titleWithState(t.relay.states[link.state])}</h2>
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
          end={<Button type="submit">{t.change}</Button>}
          label={t.relay.own}
          name="relay"
          placeholder={t.relay.ownHint}
        />
      </form>
      {isOfficial ? (
        <p>{t.relay.usingOfficial}</p>
      ) : (
        <Button onClick={() => change.mutate(() => ipc.setRelay(OFFICIAL_RELAY))}>
          {t.relay.useOfficial}
        </Button>
      )}
      {link.state === "signedOut" && <p role="alert">{t.relay.signedOutNote}</p>}
      {link.state === "failed" && <ErrorText error={link.reason} />}
      <ErrorText error={change.error} />
      {devices.length > 0 && <p className="note">{t.relay.changedNote}</p>}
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
  const t = useWords();
  const { code } = offer;
  const left = useCountdown(offer);
  const copy = useMutation({ mutationFn: () => navigator.clipboard.writeText(code) });
  return (
    <>
      <p className="note">{describeGrant(t, offer, projects)}</p>
      <QrCode text={code} />
      <p className="note count" role="timer">
        {t.share.oneDevice(left)}
      </p>
      <TextField
        end={<Button onClick={() => copy.mutate()}>{copy.isSuccess ? t.copied : t.copy}</Button>}
        label={t.join.code}
        onFocus={(event) => event.currentTarget.select()}
        readOnly
        value={code}
      />
      <p className="note">{t.share.codeNote}</p>
      <ErrorText error={copy.error} />
      <div className="actions">
        <Button onClick={cancel}>{t.cancel}</Button>
      </div>
    </>
  );
}

// The Host tells how long the code is good for only once.
function useCountdown(offer: NonNullable<Remote["offer"]>) {
  const [until] = useState(() => Date.now() + offer.seconds * 1_000);
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 1_000);
    return () => clearInterval(timer);
  }, []);
  const seconds = Math.max(0, Math.round((until - now) / 1_000));
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;
}

function QrCode({ text }: { text: string }) {
  const t = useWords();
  const { data, size } = encode(text, { border: 4 });
  const path = data.flatMap((row, y) =>
    row.map((isDark, x) => (isDark ? `M${x} ${y}h1v1h-1z` : "")),
  );
  return (
    <svg aria-label={t.share.qrCode} className="qr" role="img" viewBox={`0 0 ${size} ${size}`}>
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

const Devices = ({ devices, projects, revoke, setGrant }: DevicesProps) => {
  const t = useWords();
  return devices.length === 0 ? (
    <p className="note">{t.share.noDevices}</p>
  ) : (
    <ul aria-label={t.share.devices} className="box">
      {devices.map((device) => (
        <li key={device.id}>
          <span className="grow">
            <strong>{device.name}</strong>{" "}
            <span className="note">
              {device.isConnected ? t.share.online : t.share.offline} ·{" "}
              {describeGrant(t, device, projects)}
            </span>
          </span>
          <AccessOfDevice device={device} projects={projects} setGrant={setGrant} />
          <Confirm
            isIcon
            label={t.remove}
            note={t.share.removeNote(device.name)}
            run={() => revoke(device.id)}
          />
        </li>
      ))}
    </ul>
  );
};

function AccessOfDevice({
  device,
  projects,
  setGrant,
}: Pick<DevicesProps, "projects" | "setGrant"> & { device: Remote["devices"][number] }) {
  const t = useWords();
  const [isOpen, setIsOpen] = useState(false);
  return (
    <Dialog
      isOpen={isOpen}
      onOpenChange={setIsOpen}
      title={t.share.accessOf(device.name)}
      trigger={<Button>{t.share.access}</Button>}
    >
      <GrantForm
        initial={device}
        label={t.save}
        projects={projects}
        submit={(grant) => {
          setGrant(device.id, grant);
          setIsOpen(false);
        }}
      />
    </Dialog>
  );
}

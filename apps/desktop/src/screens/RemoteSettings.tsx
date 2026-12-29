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
  off: "Off",
  connecting: "Connecting…",
  online: "Connected",
  signedOut: "Sign in needed",
  failed: "Can’t connect",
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
    <Dialog isOpen={isOpen} onOpenChange={setIsOpen} title="Share" trigger={<Button>Share</Button>}>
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
    <section aria-label="Share">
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
              <p>Sharing needs a Relay.</p>
              <Button onClick={openRelay}>Set up Relay</Button>
            </div>
          )}
          <GrantForm
            initial={suggested}
            isDisabled={!isOnline}
            label="Create code"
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
    <section aria-label="Devices">
      <div className="title">
        <h2>Devices</h2>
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
      <h2>Relay: {LINKS[link.state]}</h2>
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
          end={<Button type="submit">Change</Button>}
          label="Your own Relay"
          name="relay"
          placeholder="wss://… (empty turns it off)"
        />
      </form>
      {isOfficial ? (
        <p>Using the official Relay.</p>
      ) : (
        <Button onClick={() => change.mutate(() => ipc.setRelay(OFFICIAL_RELAY))}>
          Use the official Relay
        </Button>
      )}
      {link.state === "signedOut" && (
        <p role="alert">The official Relay needs an account. Your own Relay works without one.</p>
      )}
      {link.state === "failed" && <ErrorText error={link.reason} />}
      <ErrorText error={change.error} />
      {devices.length > 0 && (
        <p className="note">After you change the Relay, share a new code with each device.</p>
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
  const left = useCountdown(offer);
  const copy = useMutation({ mutationFn: () => navigator.clipboard.writeText(code) });
  return (
    <>
      <p className="note">{describeGrant(offer, projects)}</p>
      <QrCode text={code} />
      <p className="note count" role="timer">
        1 device · {left}
      </p>
      <TextField
        end={<Button onClick={() => copy.mutate()}>{copy.isSuccess ? "Copied" : "Copy"}</Button>}
        label="Code"
        onFocus={(event) => event.currentTarget.select()}
        readOnly
        value={code}
      />
      <p className="note">Scan it with Mobile, or paste it into “Join another PC” on another PC.</p>
      <ErrorText error={copy.error} />
      <div className="actions">
        <Button onClick={cancel}>Cancel</Button>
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
  const { data, size } = encode(text, { border: 4 });
  const path = data.flatMap((row, y) =>
    row.map((isDark, x) => (isDark ? `M${x} ${y}h1v1h-1z` : "")),
  );
  return (
    <svg aria-label="QR code" className="qr" role="img" viewBox={`0 0 ${size} ${size}`}>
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
    <p className="note">No devices yet.</p>
  ) : (
    <ul aria-label="Devices" className="box">
      {devices.map((device) => (
        <li key={device.id}>
          <span className="grow">
            <strong>{device.name}</strong>{" "}
            <span className="note">
              {device.isConnected ? "Online" : "Offline"} · {describeGrant(device, projects)}
            </span>
          </span>
          <AccessOfDevice device={device} projects={projects} setGrant={setGrant} />
          <Confirm
            isIcon
            label="Remove"
            note={`${device.name} can’t connect again without a new code.`}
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
      title={`Access of ${device.name}`}
      trigger={<Button>Access</Button>}
    >
      <GrantForm
        initial={device}
        label="Save"
        projects={projects}
        submit={(grant) => {
          setGrant(device.id, grant);
          setIsOpen(false);
        }}
      />
    </Dialog>
  );
}

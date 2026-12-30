import { isSignedIn, onSignIn } from "./devAccount";
import type { Grant, Remote } from "./ipc";
import { both } from "./devText";

const CONNECT_MS = 300;
const OFFICIAL = "official";
const OFFICIAL_ADDRESS = "wss://relay.example";
const NO_KEYS = "A".repeat(128);

let relay: string | null = null;
let link: Remote["link"] = { state: "off" };
let devices: Remote["devices"] = [
  {
    id: "1",
    name: "Test device 1",
    isConnected: true,
    role: "guest",
    scope: { type: "projects", ids: ["default"] },
  },
  {
    id: "2",
    name: "Test device 2",
    isConnected: false,
    role: "owner",
    scope: { type: "allProjects" },
  },
];
let offer: Remote["offer"] = null;
let changed = () => {};

function connect() {
  const isAllowed = relay !== OFFICIAL || isSignedIn();
  if (relay === null || !isAllowed) {
    link = { state: relay === null ? "off" : "signedOut" };
    return;
  }
  const connecting: Remote["link"] = { state: "connecting" };
  link = connecting;
  setTimeout(() => {
    if (link === connecting) link = { state: "online" };
    changed();
  }, CONNECT_MS);
}

onSignIn(() => {
  if (relay !== OFFICIAL) return;
  connect();
  changed();
});

type Args = { relay: string | null; id: string; grant: Grant; changed: () => void };

const commands: Record<string, (args: Args) => unknown> = {
  remote: () => ({ relay, link, devices, offer }),
  watch_remote(args) {
    changed = args.changed;
  },
  set_relay(args) {
    const isAddress = args.relay !== null && args.relay !== OFFICIAL;
    if (isAddress && !/^wss?:\/\/[^/?#@\s]+$/.test(args.relay!)) {
      throw both(
        `not of the form wss://<host>: "${args.relay}"`,
        `wss://<ホスト> の形で入力してください："${args.relay}"`,
      );
    }
    relay = args.relay;
    offer = null;
    connect();
  },
  offer_pairing({ grant }) {
    const address = btoa(relay === OFFICIAL ? OFFICIAL_ADDRESS : (relay ?? "")).replaceAll("=", "");
    offer = { code: `viiiv1:${NO_KEYS}${address}`, seconds: 300, ...grant };
  },
  cancel_pairing() {
    offer = null;
  },
  set_grant({ id, grant }) {
    devices = devices.map((device) => (device.id === id ? { ...device, ...grant } : device));
  },
  revoke_device({ id }) {
    devices = devices.filter((device) => device.id !== id);
  },
};

// Looks like the remote part of the Host, but connects to nothing.
export function runRemote(command: string, args: Record<string, unknown> | undefined) {
  const run = commands[command];
  if (!run) return undefined;
  const result = run(args as Args);
  if (command !== "remote") changed();
  return Promise.resolve(result ?? null);
}

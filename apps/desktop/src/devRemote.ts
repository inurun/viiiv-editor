import type { Remote } from "./ipc";

const CONNECT_MS = 300;
const NO_KEYS = "A".repeat(128);

let relay: string | null = null;
let link: Remote["link"] = { state: "off" };
let devices: Remote["devices"] = [
  { id: "1", name: "開発用の端末 1", isConnected: true },
  { id: "2", name: "開発用の端末 2", isConnected: false },
];
let offer: Remote["offer"] = null;
let changed = () => {};

type Args = { relay: string | null; id: string; changed: () => void };

const commands: Record<string, (args: Args) => unknown> = {
  remote: () => ({ relay, link, devices, offer }),
  watch_remote(args) {
    changed = args.changed;
  },
  set_relay(args) {
    if (args.relay !== null && !/^wss?:\/\/[^/?#@\s]+$/.test(args.relay)) {
      throw `not of the form wss://<host>: "${args.relay}"`;
    }
    relay = args.relay;
    offer = null;
    link = { state: relay === null ? "off" : "connecting" };
    setTimeout(() => {
      if (relay !== null) link = { state: "online" };
      changed();
    }, CONNECT_MS);
  },
  offer_pairing() {
    const address = btoa(relay ?? "").replaceAll("=", "");
    offer = { code: `viiiv1:${NO_KEYS}${address}`, seconds: 300 };
  },
  cancel_pairing() {
    offer = null;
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

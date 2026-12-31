import { randomBytes } from "node:crypto";

import type { ScriptKey, Speaker } from "@viiiv/client";
import { connectHost, readPairingCode, type Pairing } from "@viiiv/remote";

import { until } from "./host.ts";

const random = (length: number) => new Uint8Array(randomBytes(length));

type Frame = { isSent: boolean; bytes: Uint8Array };

// Everything that the Relay sees of a phone, with a delay and a way to interfere.
export function createWire(delayMs = 0) {
  const frames: Frame[] = [];
  const sockets: { real: WebSocket; seen: EventTarget }[] = [];
  const wire = {
    frames,
    delayMs,
    isDown: false,
    change: (frame: Frame): Uint8Array[] => [frame.bytes],
    // Ends the connection without a word, as a phone that loses its network does.
    cut() {
      sockets.at(-1)?.seen.dispatchEvent(new CloseEvent("close", { code: 1006 }));
    },
    replay: (bytes: Uint8Array) => sockets.at(-1)?.real.send(bytes as Uint8Array<ArrayBuffer>),
    open(url: string) {
      const real = new WebSocket(wire.isDown ? "ws://127.0.0.1:1" : url);
      const seen = new EventTarget();
      sockets.push({ real, seen });
      const later = (run: () => void) => setTimeout(run, wire.delayMs / 2);
      const receive = (data: unknown) => seen.dispatchEvent(new MessageEvent("message", { data }));

      real.binaryType = "arraybuffer";
      real.addEventListener("open", () => later(() => seen.dispatchEvent(new Event("open"))));
      real.addEventListener("close", ({ code }) =>
        seen.dispatchEvent(new CloseEvent("close", { code })),
      );
      real.addEventListener("message", ({ data }) =>
        later(() => {
          if (typeof data === "string") return void receive(data);
          const frame = { isSent: false, bytes: new Uint8Array(data as ArrayBuffer) };
          frames.push(frame);
          for (const bytes of wire.change(frame)) receive(Uint8Array.from(bytes).buffer);
        }),
      );

      const facade = Object.assign(seen, {
        binaryType: "arraybuffer",
        close: () => real.close(),
        send(data: string | Uint8Array<ArrayBuffer>) {
          if (typeof data === "string") return void later(() => real.send(data));
          const frame = { isSent: true, bytes: data };
          frames.push(frame);
          for (const bytes of wire.change(frame)) {
            later(() => {
              if (real.readyState === WebSocket.OPEN) real.send(bytes as Uint8Array<ArrayBuffer>);
            });
          }
        },
      });
      Object.defineProperty(facade, "readyState", { get: () => real.readyState });
      return facade as unknown as WebSocket;
    },
  };
  return wire;
}

export type Wire = ReturnType<typeof createWire>;

// Hears each sound at once.
const speaker: Speaker = {
  startSound: (bytes) => ({
    isDone: Promise.resolve(true),
    isStarted: Promise.resolve(),
    ms: () => bytes.length,
    stop: () => {},
  }),
  onNothing: () => {},
};

// The part of the phone app below its screen.
export function startPhone(given: string | Pairing, wire = createWire(), name = "e2e phone") {
  let pairing = typeof given === "string" ? readPairingCode(given, random) : given;
  const host = connectHost({
    pairing,
    name,
    random,
    speaker,
    open: wire.open,
    onPaired(paired) {
      pairing = paired;
    },
  });
  const workspace = () => {
    const current = host.workspace.get();
    if (!current) throw new Error("no Script is open");
    return current;
  };
  // Looks at the panel of the selected row, as the screen does.
  let leave: (() => void) | undefined;
  host.workspace.subscribe(() => {
    leave?.();
    leave =
      host.workspace.get()?.panels.subscribe({ surface: "inspector" }, () => {}) ?? (() => {});
  });
  // A Script is open before its first rows are there.
  const isShown = () => (host.workspace.get()?.rows.view().total ?? 0) > 0;
  const panel = () => workspace().panels.get({ surface: "inspector" });
  return {
    host,
    wire,
    workspace,
    panel,
    pairing: () => pairing,
    // Goes to another Script and waits for its rows.
    async go(at: ScriptKey) {
      host.open(at);
      await until(() => host.workspace.get()?.at === at && workspace().rows.view().total > 0);
    },
    text: (id: number) => workspace().rows.get(id)?.text,
    node(plugin: string, kind: string) {
      const shown = panel()?.plugins.find((other) => other.plugin === plugin);
      return shown?.tree?.find((node) => node.kind === kind);
    },
    ready: () => until(() => host.state.get() === "online" && isShown()),
    async edit(id: number, text: string) {
      const { slots } = workspace();
      slots.input(`text:${id}`, text);
      await slots.commit(`text:${id}`);
      return slots.get(`text:${id}`);
    },
  };
}

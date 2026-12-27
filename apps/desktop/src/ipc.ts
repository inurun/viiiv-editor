import { Channel, invoke as invokeHost } from "@tauri-apps/api/core";
import type { Kind, Panel, Row } from "@viiiv/client";
import type { SlotValue } from "@viiiv/ui-tree";

import { tracer } from "./trace";

export type Window = { ver: number; start: number; total: number; rows: Row[] };
export type Match = { index: number; id: number; text: string };

export type Capability =
  | { "read-ext": string }
  | {
      "run-command": {
        name: string;
        program: string;
        args: ({ literal: string } | { choice: string[] } | "path")[];
        folder: "artifacts" | "plugin-data";
      };
    }
  | {
      "connect-http": {
        name: string;
        origin: string;
        routes: { method: string; path: string }[];
      };
    };

export type Endpoint = { name: string; declared: string; origin: string };

export type Plugin = {
  id: string;
  version: string;
  tier: "built-in" | "official" | "verified" | "third-party";
  isEnabled: boolean;
  approved: Capability[];
  pending: Capability[];
  endpoints: Endpoint[];
};

export type Remote = {
  relay: string | null;
  link: { state: "off" | "connecting" | "online" } | { state: "failed"; reason: string };
  devices: { id: string; name: string; isConnected: boolean }[];
  offer: { code: string; seconds: number } | null;
};

// The literal import.meta.env.DEV lets production builds drop the development Host.
async function request<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  if (import.meta.env.DEV && !("__TAURI_INTERNALS__" in globalThis)) {
    const devHost = await import("./devHost");
    return devHost.invoke(command, args) as Promise<T>;
  }
  return invokeHost<T>(command, args);
}

function invoke<T>(command: string, args?: Record<string, unknown>) {
  const run = () => request<T>(command, args);
  return tracer ? tracer.measure(`host.${command}`, run) : run();
}

// A channel exists only inside Tauri. The development Host calls the function itself.
const callback = (listener: () => void) =>
  "__TAURI_INTERNALS__" in globalThis ? new Channel(listener) : listener;

let writes: Promise<unknown> = Promise.resolve();
let openings = 0;

const read = <T>(command: string, args?: Record<string, unknown>) =>
  writes.then(() => invoke<T>(command, args));

// Tauri runs async commands concurrently, so writes are chained to keep the order of user actions.
function chain<T>(run: () => Promise<T>) {
  const next = writes.then(run);
  writes = next.catch(() => {});
  return next;
}

const write = <T>(command: string, args?: Record<string, unknown>) =>
  chain(() => invoke<T>(command, args));

function writer() {
  const opening = openings;
  const own = (command: string, args: Record<string, unknown>) =>
    chain(async () => {
      if (opening !== openings) throw new Error("別の Script を開いています");
      await invoke<void>(command, args);
    });
  // `base` is the version that the person saw, so the Host can refuse to hide a newer change.
  return {
    setText: (id: number, text: string, base: number) => own("set_text", { id, text, base }),
    act: (row: number, plugin: string, action: string, base: number) =>
      own("plugin_action", { row, plugin, action, base }),
    setSlot: (row: number, plugin: string, slot: string, value: SlotValue, base: number) =>
      own("plugin_slot", { row, plugin, slot, value, base }),
  };
}

export const ipc = {
  openScript: (dir: string) =>
    chain(async () => {
      await invoke<void>("open_script", { dir });
      openings++;
    }),
  writer,
  window: (start: number, count: number) => read<Window>("window", { start, count }),
  search: (query: string) => read<Match[]>("search", { query }),
  insertRow: (after: number | null, kind: Kind, text: string) =>
    write<number>("insert_row", { after, kind, text }),
  deleteRow: (id: number, base: number) => write<void>("delete_row", { id, base }),
  undo: () => write<void>("undo"),
  redo: () => write<void>("redo"),
  flush: () => write<void>("flush"),
  panel: (row: number) => read<Panel | null>("panel", { row }),
  artifact: (plugin: string, path: string) => read<ArrayBuffer>("artifact", { plugin, path }),
  plugins: () => read<Plugin[]>("plugins"),
  enablePlugin: (plugin: string, isEnabled: boolean) =>
    write<void>("enable_plugin", { plugin, isEnabled }),
  approvePlugin: (plugin: string, shown: Capability[]) =>
    write<void>("approve_plugin", { plugin, shown }),
  revokePlugin: (plugin: string) => write<void>("revoke_plugin", { plugin }),
  setOrigin: (plugin: string, endpoint: string, origin: string | null) =>
    write<void>("set_origin", { plugin, endpoint, origin }),
  reloadPlugin: (plugin: string) => write<void>("reload_plugin", { plugin }),
  // The Host calls only the latest listener, and not for what this window did itself.
  watch: (listener: () => void) => write<void>("watch", { changed: callback(listener) }),
  remote: () => read<Remote>("remote"),
  // The Host calls only the latest listener.
  watchRemote: (listener: () => void) =>
    write<void>("watch_remote", { changed: callback(listener) }),
  setRelay: (relay: string | null) => write<void>("set_relay", { relay }),
  offerPairing: () => write<void>("offer_pairing"),
  cancelPairing: () => write<void>("cancel_pairing"),
  revokeDevice: (id: string) => write<void>("revoke_device", { id }),
};

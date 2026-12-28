import { Channel, invoke as invokeHost } from "@tauri-apps/api/core";
import type {
  Account,
  AccountManager,
  Capability,
  Kind,
  Manager,
  Offer,
  Panel,
  Row,
  Store,
} from "@viiiv/client";
import type { SlotValue } from "@viiiv/ui-tree";

import { tracer } from "./trace";

export type Window = { ver: number; start: number; total: number; rows: Row[] };
export type Match = { index: number; id: number; text: string };

// Stands for the address of the Relay that needs an account.
export const OFFICIAL_RELAY = "official";

export type Remote = {
  relay: string | null;
  link:
    | { state: "off" | "connecting" | "online" | "signedOut" }
    | { state: "failed"; reason: string };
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
  store: () => read<Store>("store"),
  // The Host calls only the latest listener.
  watchStore: (listener: () => void) => write<void>("watch_store", { changed: callback(listener) }),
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
  account: () => read<Account>("account"),
  // The Host calls only the latest listener.
  watchAccount: (listener: () => void) =>
    write<void>("watch_account", { changed: callback(listener) }),
};

// The Host asks a server, which must not hold up edits.
export const accountManager: AccountManager = {
  startEmail: (email) => request<void>("start_email", { email }),
  verifyEmail: (code) => request<void>("verify_email", { code }),
  startGoogle: () => request<void>("start_google"),
  cancelSignIn: () => request<void>("cancel_sign_in"),
  refresh: () => request<void>("refresh_account"),
  signOut: () => request<void>("sign_out"),
};

// Downloads take long on purpose, so they neither hold up edits nor count as slow.
export const manager: Manager = {
  refresh: () => request<void>("refresh_store"),
  install: ({ id, sha256 }: Offer) => request<void>("install_plugin", { plugin: id, sha256 }),
  sideload: (from) => request<void>("sideload_plugin", { from }),
  updateApp: (version) => request<void>("update_app", { version }),
  remove: (plugin) => write<void>("remove_plugin", { plugin }),
  enable: (plugin, isEnabled) => write<void>("enable_plugin", { plugin, isEnabled }),
  approve: (plugin: string, shown: Capability[]) =>
    write<void>("approve_plugin", { plugin, shown }),
  revoke: (plugin) => write<void>("revoke_plugin", { plugin }),
  setOrigin: (plugin, endpoint, origin) => write<void>("set_origin", { plugin, endpoint, origin }),
  reload: (plugin) => write<void>("reload_plugin", { plugin }),
};

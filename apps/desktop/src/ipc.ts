import { Channel, invoke as invokeHost } from "@tauri-apps/api/core";
import type {
  Account,
  AccountManager,
  Capability,
  ChosenNotes,
  ExportView,
  History,
  Kind,
  Manager,
  NotesPage,
  NotesQuery,
  Offer,
  Panel,
  Person,
  Review,
  Role,
  Row,
  ScriptKey,
  Store,
  Surface,
  SurfaceView,
  Time,
} from "@viiiv/client";
import { type Text } from "@viiiv/i18n";
import type { Pairing } from "@viiiv/remote";
import type { SlotValue } from "@viiiv/ui-tree";

import type { Heard } from "./script/playback";
import { tracer } from "./trace";

export type Window = {
  ver: number;
  start: number;
  total: number;
  rows: Row[];
  // Those of the held rows that are not in the Script anymore.
  gone: number[];
  // The one that was started last.
  export: ExportView | null;
  review: Review;
} & History;
export type Match = { index: number; id: number; text: string };

export type News = "content" | "people";

// `path` is only there for a folder that a person has registered.
export type Project = {
  id: string;
  name: Text;
  path: string | null;
  scripts: string[];
  // When it was opened last. Null if it never was.
  openedMs: number | null;
  // Whether its folder is not where it was.
  isMissing: boolean;
};

// What the list of Scripts tells about one. `found` is the first line that has what was looked for.
export type ScriptView = {
  id: string;
  preview: string;
  lines: number;
  lengthMs: number;
  editedMs: number | null;
  // The names of those that were set up for it.
  speakers: Text[];
  found: string | null;
};

// The keys that a person has chosen for commands. Null for one that shall have none.
export type Chosen = Readonly<Record<string, string | null>>;

export type Voices = {
  // Those that could be made now.
  missing: number;
  making: { done: number; total: number } | null;
  // Where the first of them is and what went wrong there.
  failed: { count: number; row: number; index: number; reason: Text } | null;
  // Of the whole Script when it is played.
  lengthMs: number;
};

export type Media = "audio" | "image" | "video";
// `path` is seen from the folder of the Project, with `/` between the folders.
export type Asset = { path: string; media: Media; bytes: number; editedMs: number | null };
// `isCut` says that the Project has more files than were looked at.
export type Assets = { files: Asset[]; isCut: boolean };

// A Host of another PC. `me` is what the others there call this PC.
export type JoinedHost = {
  id: string;
  name: string;
  me: string;
  pairing: Pairing;
  last: ScriptKey | null;
};

// What this window is for.
export type Subject = { type: "project"; id: string } | { type: "joined"; host: JoinedHost };

export type Scope =
  | { type: "allProjects" }
  | { type: "projects"; ids: string[] }
  | { type: "scripts"; ids: ScriptKey[] };
export type Grant = { role: Role; scope: Scope };

// Stands for the address of the Relay that needs an account.
export const OFFICIAL_RELAY = "official";

export type Remote = {
  relay: string | null;
  link:
    | { state: "off" | "connecting" | "online" | "signedOut" }
    | { state: "failed"; reason: Text };
  devices: ({ id: string; name: string; isConnected: boolean } & Grant)[];
  offer: ({ code: string; seconds: number } & Grant) | null;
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
const callback = <T>(listener: (message: T) => void) =>
  "__TAURI_INTERNALS__" in globalThis ? new Channel<T>(listener) : listener;

let writes: Promise<unknown> = Promise.resolve();

const read = <T>(command: string, args?: Record<string, unknown>) =>
  writes.then(() => invoke<T>(command, args));

// Tauri runs async commands concurrently, so writes are chained to keep the order of user actions.
function write<T>(command: string, args?: Record<string, unknown>) {
  const next = writes.then(() => invoke<T>(command, args));
  writes = next.catch(() => {});
  return next;
}

// The Host calls only the latest listener of this window.
const watch = (command: string) => (listener: () => void) =>
  write<void>(command, { changed: callback(listener) });

// One Script of the Project that this window shows.
// `base` is the version that the person saw, so the Host can refuse to hide a newer change.
export const scriptIpc = (script: string) => ({
  // `changed` hears only what others do there.
  open: (changed: (news: News) => void) =>
    write<void>("open_script", { script, changed: callback(changed) }),
  people: () => read<Person[]>("people", { script }),
  selectRow: (row: number | null) => write<void>("select_row", { script, row }),
  window: (start: number, count: number, held: readonly number[]) =>
    read<Window>("window", { script, start, count, held }),
  search: (query: string) => read<Match[]>("search", { script, query }),
  outline: () => read<Match[]>("outline", { script }),
  replaceText: (query: string, replacement: string, base: number) =>
    write<number>("replace_text", { script, query, replacement, base }),
  // Tells the last of them.
  insertRows: (after: number | null, kind: Kind, texts: readonly string[], like?: number) =>
    write<number>("insert_rows", { script, after, kind, texts, like: like ?? null }),
  duplicateRows: (ids: readonly number[], base: number) =>
    write<void>("duplicate_rows", { script, ids, base }),
  mergeRows: (ids: readonly number[], base: number) =>
    write<void>("merge_rows", { script, ids, base }),
  moveRows: (ids: readonly number[], after: number | null, base: number) =>
    write<void>("move_rows", { script, ids, after, base }),
  // In the order of the Script.
  rowTexts: (ids: readonly number[]) => read<string[]>("row_texts", { script, ids }),
  deleteRows: (ids: readonly number[], base: number) =>
    write<void>("delete_rows", { script, ids, base }),
  setText: (id: number, text: string, base: number) =>
    write<void>("set_text", { script, id, text, base }),
  setTime: (id: number, time: Time, base: number) =>
    write<void>("set_time", { script, id, time, base }),
  undo: () => write<void>("undo", { script }),
  redo: () => write<void>("redo", { script }),
  notes: (query: NotesQuery) => read<NotesPage>("notes", { script, query }),
  acceptNotes: (chosen: ChosenNotes) => write<void>("accept_notes", { script, chosen }),
  dismissNotes: (chosen: ChosenNotes) => write<void>("dismiss_notes", { script, chosen }),
  stopCheck: (plugin: string) => write<void>("stop_check", { script, plugin }),
  flush: () => write<void>("flush", { script }),
  // One for each view, which is null if its row is gone.
  panels: (views: readonly SurfaceView[]) =>
    read<(Panel<Text> | null)[]>("panels", { script, views }),
  act: (view: SurfaceView, plugin: string, action: string, base: number) =>
    write<void>("plugin_action", { script, view, plugin, action, base }),
  setSlot: (view: SurfaceView, plugin: string, slot: string, value: SlotValue, base: number) =>
    write<void>("plugin_slot", { script, view, plugin, slot, value, base }),
  setSlots: (
    where: { surface: Surface; plugin: string; slot: string },
    rows: readonly number[],
    value: SlotValue,
    base: number,
  ) => write<void>("plugin_slots", { script, ...where, rows, value, base }),
  artifact: (plugin: string, path: string) =>
    read<ArrayBuffer>("artifact", { script, plugin, path }),
  voices: () => read<Voices>("voices", { script }),
  updateVoices: () => write<void>("update_voices", { script }),
  stopVoices: () => write<void>("stop_voices", { script }),
  heard: (row: number | null, ms: number) => read<Heard>("heard", { script, row, ms }),
});

export type ScriptIpc = ReturnType<typeof scriptIpc>;

export const ipc = {
  subject: () => read<Subject>("subject"),
  projects: () => read<Project[]>("projects"),
  watchProjects: watch("watch_projects"),
  createProject: (name: string) => write<string>("create_project", { name }),
  // `canMake` says that a person wants a Project in a folder that is none yet.
  registerProject: (path: string, canMake = false) =>
    write<string>("register_project", { path, canMake }),
  relocateProject: (project: string, path: string) =>
    write<void>("relocate_project", { project, path }),
  // Its folder keeps its name.
  renameProject: (project: string, name: string) =>
    write<void>("rename_project", { project, name }),
  unregisterProject: (project: string) => write<void>("unregister_project", { project }),
  openProject: (project: string) => write<void>("open_project", { project }),
  createScript: (script: string) => write<void>("create_script", { script }),
  renameScript: (script: string, to: string) => write<void>("rename_script", { script, to }),
  deleteScript: (script: string) => write<void>("delete_script", { script }),
  scriptViews: (query: string) => read<ScriptView[]>("script_views", { query }),
  // Large files take long, so they do not wait for edits.
  assets: () => request<Assets>("assets"),
  asset: (path: string) => request<ArrayBuffer>("asset", { path }),
  openProjectFolder: () => request<void>("open_project_folder"),
  openExportsFolder: () => request<void>("open_exports_folder"),
  store: () => read<Store>("store"),
  watchStore: watch("watch_store"),
  remote: () => read<Remote>("remote"),
  watchRemote: watch("watch_remote"),
  setRelay: (relay: string | null) => write<void>("set_relay", { relay }),
  offerPairing: (grant: Grant) => write<void>("offer_pairing", { grant }),
  cancelPairing: () => write<void>("cancel_pairing"),
  revokeDevice: (id: string) => write<void>("revoke_device", { id }),
  setGrant: (id: string, grant: Grant) => write<void>("set_grant", { id, grant }),
  joinedHosts: () => read<{ id: string; name: string }[]>("joined_hosts"),
  joinHost: (host: JoinedHost) => write<void>("join_host", { host }),
  // The window of a joined Host may only read them.
  keybindings: () => read<Chosen>("keybindings"),
  watchKeybindings: watch("watch_keybindings"),
  chooseKeys: (command: string, keys: string | null) =>
    write<void>("choose_keys", { command, keys }),
  resetKeys: (command: string) => write<void>("reset_keys", { command }),
  resetAllKeys: () => write<void>("reset_all_keys"),
  // Only for the window of a joined Host.
  joinedPaired: (secret: string) => write<void>("joined_paired", { secret }),
  joinedOpened: (last: ScriptKey) => write<void>("joined_opened", { last }),
  openJoined: (id: string) => write<void>("open_joined", { id }),
  forgetJoined: (id: string) => write<void>("forget_joined", { id }),
  account: () => read<Account>("account"),
  watchAccount: watch("watch_account"),
};

// The Host asks a server, which must not hold up edits.
export const accountManager: AccountManager = {
  startSignIn: () => request<void>("start_sign_in"),
  finishSignIn: (url) => request<void>("finish_sign_in", { url }),
  cancelSignIn: () => request<void>("cancel_sign_in"),
  refresh: () => request<void>("refresh_account"),
  signOut: () => request<void>("sign_out"),
};

// Opens in the browser of this PC, even from the window of a joined Host.
export const openAccountPage = () => request<void>("open_account_page");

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

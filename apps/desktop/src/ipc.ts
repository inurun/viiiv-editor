import { invoke } from "@tauri-apps/api/core";

export type Kind = "line" | "section";

export type Row = {
  id: number;
  kind: Kind;
  text: string;
  pitch: number[] | null;
  speed: number | null;
};

export type Window = { start: number; total: number; rows: Row[] };
export type Summary = { total: number; ver: number };
export type Match = { index: number; id: number; text: string };

let writes: Promise<unknown> = Promise.resolve();

const read = <T>(command: string, args?: Record<string, unknown>) =>
  writes.then(() => invoke<T>(command, args));

// Tauri runs async commands concurrently, so writes are chained to keep the order of user actions.
function write<T>(command: string, args?: Record<string, unknown>) {
  const next = read<T>(command, args);
  writes = next.catch(() => {});
  return next;
}

export const ipc = {
  openScript: (dir: string) => write<Summary>("open_script", { dir }),
  summary: () => read<Summary>("summary"),
  window: (start: number, count: number) => read<Window>("window", { start, count }),
  row: (id: number) => read<Row | null>("row", { id }),
  search: (query: string) => read<Match[]>("search", { query }),
  insertRow: (after: number | null, kind: Kind, text: string) =>
    write<number>("insert_row", { after, kind, text }),
  deleteRow: (id: number) => write<void>("delete_row", { id }),
  setText: (id: number, text: string) => write<void>("set_text", { id, text }),
  setExt: (id: number, ns: string, value: unknown) => write<void>("set_ext", { id, ns, value }),
  undo: () => write<void>("undo"),
  redo: () => write<void>("redo"),
  flush: () => write<void>("flush"),
};

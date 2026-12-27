import { invoke as invokeHost } from "@tauri-apps/api/core";

import { tracer } from "./trace";

export type Kind = "line" | "section";

export type Row = {
  id: number;
  kind: Kind;
  text: string;
  pitch: number[] | null;
  speed: number | null;
};

export type Window = { start: number; total: number; rows: Row[] };
export type Match = { index: number; id: number; text: string };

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
  return {
    setText: (id: number, text: string) => own("set_text", { id, text }),
    setExt: (id: number, ns: string, value: unknown) => own("set_ext", { id, ns, value }),
    unsetExt: (id: number, ns: string) => own("unset_ext", { id, ns }),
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
  row: (id: number) => read<Row | null>("row", { id }),
  search: (query: string) => read<Match[]>("search", { query }),
  insertRow: (after: number | null, kind: Kind, text: string) =>
    write<number>("insert_row", { after, kind, text }),
  deleteRow: (id: number) => write<void>("delete_row", { id }),
  undo: () => write<void>("undo"),
  redo: () => write<void>("redo"),
  flush: () => write<void>("flush"),
};

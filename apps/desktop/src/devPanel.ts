import type { ExportView, Panel, SurfaceView, Time } from "@viiiv/client";
import { textOf, type Text } from "@viiiv/i18n";
import type { SlotValue } from "@viiiv/ui-tree";

import type { DevCheck } from "./devNotes";
import { artifacts, type DevRow } from "./devPlugins";
import { enabled, find, isApproved, runStore } from "./devStore";
import { both } from "./devText";

const JOB_MS = 300;

const EXPORT_STEP_MS = 400;

const busy = new Map<string, number>();
const failures = new Map<string, Text>();
const exports = new Map<string, ExportView>();
let exported = 0;
let changed = () => {};

export function panel(
  view: SurfaceView,
  row: DevRow,
  rows: readonly DevRow[],
  settings: DevRow["ext"],
  ver: number,
): Panel<Text> {
  const { ext: _, ...shown } = row;
  return {
    ver,
    view,
    row: row.id === 0 ? null : shown,
    plugins: enabled(view.surface).map((plugin) => ({
      plugin,
      tree: find(plugin).behavior.render(row, {
        surface: view.surface,
        rows,
        settings,
        selected: view.row,
      }),
      error: failures.get(`${plugin} ${row.id}`) ?? null,
      isStopped: false,
      isBusy: busy.has(`${plugin} ${row.id}`),
      ...(view.surface === "export-target" && { export: exports.get(plugin) }),
    })),
  };
}

export const isBusy = (plugin: string, row: number) => busy.has(`${plugin} ${row}`);
// Throws away what the jobs of these rows find.
export function stopJobs(rows: ReadonlySet<number>) {
  for (const key of busy.keys()) if (rows.has(Number(key.split(" ")[1]))) busy.delete(key);
}
export const failureOf = (plugin: string, row: number) => failures.get(`${plugin} ${row}`);
export const lastExport = () =>
  [...exports.values()].find(({ number }) => number === exported) ?? null;

// Goes on by itself, and stops halfway if `isWhole` is false by then.
function startExport(plugin: string, file: string, total: number, isWhole: () => boolean) {
  const number = ++exported;
  const key = `${plugin} 0`;
  failures.delete(key);
  const show = (percent: number, state: ExportView["state"]) => {
    const done = Math.round((total * Math.min(percent * 2, 100)) / 100);
    const view = { number, file, action: "export", state, done, total, percent };
    exports.set(plugin, state === "running" ? view : { ...view, atMs: Date.now() });
    changed();
  };
  const step = (percent: number) => {
    if (exports.get(plugin)?.number !== number) return;
    if (percent >= 40 && !isWhole()) {
      failures.set(
        key,
        both(
          "No audio yet. Make the audio or skip these lines",
          "まだ音声がありません。音声を作るか、これらの行を飛ばしてください",
        ),
      );
      show(40, "failed");
    } else if (percent >= 100) show(100, "done");
    else {
      show(percent, "running");
      setTimeout(step, EXPORT_STEP_MS, percent + 20);
    }
  };
  exports.set(plugin, { number, file, state: "running", done: 0, total, percent: 0 });
  setTimeout(step, 0, 0);
}

type Args = {
  view: SurfaceView;
  plugin: string;
  action: string;
  slot: string;
  value: SlotValue;
  path: string;
  changed: () => void;
};

type Store = {
  get: () => DevRow | undefined;
  rows: () => readonly DevRow[];
  set: (plugin: string, value: unknown) => void;
  setTime: (row: number, time: Time) => void;
  settings: () => DevRow["ext"];
  setSettings: (ext: DevRow["ext"]) => void;
  insert: (texts: readonly string[]) => void;
  setData: (plugin: string, value: unknown) => void;
  // Whether every line can be heard.
  isWhole: () => boolean;
  check: (plugin: string, check: DevCheck) => void;
};

// Changes the row through `store`, which may no longer have it when a job ends.
export function send(command: "plugin_action" | "plugin_slot", args: Args, store: Store) {
  const { plugin, action, slot, value } = args;
  const { behavior } = find(plugin);
  const row = store.get();
  if (!row) throw both("the row does not exist", "この行はありません");
  const { surface, row: selected } = args.view;
  const scene = { surface, rows: store.rows(), settings: store.settings(), selected };
  const reply =
    command === "plugin_action"
      ? behavior.act(row, action, scene)
      : behavior.setSlot(row, slot, value, scene);
  const { job, file, check } = reply;
  if (
    (job || file || check || reply.settings) &&
    behavior.capabilities.length > 0 &&
    !isApproved(plugin)
  ) {
    throw "capability not approved";
  }
  if ("ext" in reply) store.set(plugin, reply.ext);
  if ("data" in reply) store.setData(plugin, reply.data);
  if (file) {
    const { rows, isWhole } = store;
    startExport(plugin, file, rows().length, isWhole);
  }
  if (reply.settings) store.setSettings(reply.settings);
  if (reply.insert) store.insert(reply.insert);
  if (check) store.check(plugin, check);
  if (reply.time) store.setTime(reply.time.row, reply.time.time);
  if (!job) return;

  const started = store.get();
  const key = `${plugin} ${row.id}`;
  failures.delete(key);
  const ticket = (busy.get(key) ?? 0) + 1;
  busy.set(key, ticket);
  setTimeout(() => {
    if (busy.get(key) !== ticket) return;
    busy.delete(key);
    if (store.get() === started) {
      try {
        const result = job();
        if ("ext" in result) store.set(plugin, result.ext);
      } catch (reason) {
        failures.set(key, textOf(reason));
      }
    }
    changed();
  }, JOB_MS);
}

export function run(command: string, args: Args): unknown {
  switch (command) {
    case "watch":
      changed = args.changed;
      return;
    case "artifact": {
      const sound = artifacts.get(args.path);
      if (!sound) throw both(`${args.path} does not exist`, `${args.path} がありません`);
      return sound;
    }
    default:
      return runStore(command, args as never, () => changed());
  }
}

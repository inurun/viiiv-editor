import type { Panel, SurfaceView, Time } from "@viiiv/client";
import type { SlotValue } from "@viiiv/ui-tree";

import { artifacts, type DevRow } from "./devPlugins";
import { enabled, find, isApproved, runStore } from "./devStore";

const JOB_MS = 300;

const busy = new Map<string, number>();
let changed = () => {};

export function panel(
  view: SurfaceView,
  row: DevRow,
  rows: readonly DevRow[],
  settings: DevRow["ext"],
  ver: number,
): Panel {
  const { ext: _, ...shown } = row;
  return {
    ver,
    view,
    row: row.id === 0 ? null : shown,
    plugins: enabled(view.surface).map((plugin) => ({
      plugin,
      tree: find(plugin).behavior.render(row, { surface: view.surface, rows, settings }),
      error: null,
      isStopped: false,
      isBusy: busy.has(`${plugin} ${row.id}`),
    })),
  };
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
};

// Changes the row through `store`, which may no longer have it when a job ends.
export function send(command: "plugin_action" | "plugin_slot", args: Args, store: Store) {
  const { plugin, action, slot, value } = args;
  const { behavior } = find(plugin);
  const row = store.get();
  if (!row) throw "the row does not exist";
  const scene = { surface: args.view.surface, rows: store.rows(), settings: store.settings() };
  const reply =
    command === "plugin_action"
      ? behavior.act(row, action, scene)
      : behavior.setSlot(row, slot, value, scene);
  const { job } = reply;
  if ((job || reply.settings) && behavior.capabilities.length > 0 && !isApproved(plugin)) {
    throw "capability not approved";
  }
  if ("ext" in reply) store.set(plugin, reply.ext);
  if (reply.settings) store.setSettings(reply.settings);
  if (reply.insert) store.insert(reply.insert);
  if (reply.time) store.setTime(reply.time.row, reply.time.time);
  if (!job) return;

  const started = store.get();
  const key = `${plugin} ${row.id}`;
  const ticket = (busy.get(key) ?? 0) + 1;
  busy.set(key, ticket);
  setTimeout(() => {
    if (busy.get(key) !== ticket) return;
    busy.delete(key);
    if (store.get() === started) {
      const result = job();
      if ("ext" in result) store.set(plugin, result.ext);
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
      if (!sound) throw `${args.path} does not exist`;
      return sound;
    }
    default:
      return runStore(command, args as never, () => changed());
  }
}

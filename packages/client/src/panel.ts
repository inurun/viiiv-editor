import type { UiNode } from "@viiiv/ui-tree";

import type { Note } from "./notes.ts";
import type { Time, TimeEnd } from "./time.ts";

export type Kind = "line" | "section";
// `time` is missing if neither its start nor its end is set, and `notes` if there are none.
export type Row = { id: number; kind: Kind; text: string; time?: Time; notes?: Note[] };

export const SURFACES = {
  "speaker-picker": "Speakers",
  "line-form": "Line form",
  "line-row": "Line marks",
  "line-popover": "Proposals",
  inspector: "Inspector",
  drawer: "Fine-tune",
  "bottom-panel": "Timeline",
  "timeline-track": "Tracks",
  "review-panel": "Checks",
  "mode-view": "Mode",
  "export-target": "Export",
  "settings-page": "Script settings",
  "plugin-page": "Plugin",
  modal: "Dialog",
};
export type Surface = keyof typeof SURFACES;

// They show what belongs to other Scripts too, so the Host answers nobody else there.
const FOR_OWNERS: readonly Surface[] = ["settings-page", "plugin-page"];
const ABOUT_ROWS: readonly Surface[] = [
  "line-form",
  "line-row",
  "line-popover",
  "inspector",
  "drawer",
];

export const isForOwners = (surface: Surface) => FOR_OWNERS.includes(surface);

// A surface and the row where the person is.
export type SurfaceView = { surface: Surface; row: number | null };

export const isSameView = (a: SurfaceView, b: SurfaceView) =>
  a.surface === b.surface && a.row === b.row;

export const isEmptyView = ({ surface, row }: SurfaceView) =>
  row === null && ABOUT_ROWS.includes(surface);

// How far the last export of a plugin is, or how it ended. A later one has a higher number.
export type ExportView = {
  number: number;
  file: string;
  // Exports again.
  action?: string;
  state: "running" | "done" | "failed";
  // Rows that the plugin has seen.
  done: number;
  total: number;
  percent: number;
  atMs?: number;
};

export type PluginPanel = {
  plugin: string;
  tree: UiNode[] | null;
  error: string | null;
  isStopped: boolean;
  isBusy: boolean;
  export?: ExportView;
};
// `row` is what the view is about, which is null if that is the Script.
export type Panel = { ver: number; view: SurfaceView; row: Row | null; plugins: PluginPanel[] };

export type SlotTarget =
  | { type: "text"; row: number }
  | { type: "time"; row: number; end: TimeEnd }
  | { type: "plugin"; view: SurfaceView; plugin: string; slot: string };

const PLUGIN_SLOT = /^plugin:([a-z-]+):(\d*):([^:]+):(.*)$/s;
// A slider of the Timeline that is where the Script is played, by the contract of the surface.
const POSITION_SLOT = /^plugin:bottom-panel::[^:]+:position$/;
const HEARD_ROW = /^row:(\d+)$/;
const TEXT_SLOT = /^text:(\d+)$/;
const TIME_SLOT = /^(startMs|endMs):(\d+)$/;

export const textSlot = (row: number) => `text:${row}`;

export const timeSlot = (row: number, end: TimeEnd) => `${end}:${row}`;

export const pluginSlot = ({ surface, row }: SurfaceView, plugin: string, slot: string) =>
  `plugin:${surface}:${row ?? ""}:${plugin}:${slot}`;

// The slot of a plugin is unique only in its own tree.
export const scoped = (view: SurfaceView, plugin: string, nodes: readonly UiNode[]) =>
  nodes.map((node) =>
    "slot" in node ? { ...node, slot: pluginSlot(view, plugin, node.slot) } : node,
  );

export const isPositionSlot = (key: string) => POSITION_SLOT.test(key);

// The row that a node of the Timeline stands for.
export function rowOfNode(id: string) {
  const row = HEARD_ROW.exec(id)?.[1];
  return row === undefined ? null : Number(row);
}

export function slotTarget(key: string): SlotTarget {
  const [, surface, row, plugin, slot] = PLUGIN_SLOT.exec(key) ?? [];
  if (plugin !== undefined && slot !== undefined) {
    const view = { surface: surface as Surface, row: row ? Number(row) : null };
    return { type: "plugin", view, plugin, slot };
  }
  const [, end, line] = TIME_SLOT.exec(key) ?? [];
  if (end !== undefined) return { type: "time", row: Number(line), end: end as TimeEnd };
  const [, text] = TEXT_SLOT.exec(key) ?? [];
  if (text === undefined) throw new Error(`not a slot: ${key}`);
  return { type: "text", row: Number(text) };
}

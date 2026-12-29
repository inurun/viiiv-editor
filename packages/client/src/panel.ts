import type { UiNode } from "@viiiv/ui-tree";

import type { Time } from "./time.ts";

export type Kind = "line" | "section";
// `time` is missing if neither its start nor its end is set.
export type Row = { id: number; kind: Kind; text: string; time?: Time };

// The surfaces that the apps have a place for so far.
export const SURFACES = {
  inspector: "行",
  "speaker-picker": "話者",
  "bottom-panel": "タイムライン",
  "export-target": "書き出し",
  "settings-page": "台本の設定",
  "plugin-page": "Plugin",
};
export type Surface = keyof typeof SURFACES;

// They show what belongs to other Scripts too, so the Host answers nobody else there.
const FOR_OWNERS: readonly Surface[] = ["settings-page", "plugin-page"];

export const surfacesFor = (isOwner: boolean) =>
  (Object.keys(SURFACES) as Surface[]).filter(
    (surface) => isOwner || !FOR_OWNERS.includes(surface),
  );

// A surface and the row where the person is.
export type SurfaceView = { surface: Surface; row: number | null };

export const isSameView = (a: SurfaceView, b: SurfaceView) =>
  a.surface === b.surface && a.row === b.row;

// Every other surface is there without a row too.
export const isEmptyView = ({ surface, row }: SurfaceView) =>
  surface === "inspector" && row === null;

export type PluginPanel = {
  plugin: string;
  tree: UiNode[] | null;
  error: string | null;
  isStopped: boolean;
  isBusy: boolean;
};
// `row` is what the view is about, which is null if that is the Script.
export type Panel = { ver: number; view: SurfaceView; row: Row | null; plugins: PluginPanel[] };

export type SlotTarget =
  | { type: "text"; row: number }
  | { type: "plugin"; view: SurfaceView; plugin: string; slot: string };

const PLUGIN_SLOT = /^plugin:([a-z-]+):(\d*):([^:]+):(.*)$/s;
const TEXT_SLOT = /^text:(\d+)$/;

export const textSlot = (row: number) => `text:${row}`;

export const pluginSlot = ({ surface, row }: SurfaceView, plugin: string, slot: string) =>
  `plugin:${surface}:${row ?? ""}:${plugin}:${slot}`;

// The slot of a plugin is unique only in its own tree.
export const scoped = (view: SurfaceView, plugin: string, nodes: readonly UiNode[]) =>
  nodes.map((node) =>
    "slot" in node ? { ...node, slot: pluginSlot(view, plugin, node.slot) } : node,
  );

export function slotTarget(key: string): SlotTarget {
  const [, surface, row, plugin, slot] = PLUGIN_SLOT.exec(key) ?? [];
  if (plugin !== undefined && slot !== undefined) {
    const view = { surface: surface as Surface, row: row ? Number(row) : null };
    return { type: "plugin", view, plugin, slot };
  }
  const [, text] = TEXT_SLOT.exec(key) ?? [];
  if (text === undefined) throw new Error(`not a slot: ${key}`);
  return { type: "text", row: Number(text) };
}

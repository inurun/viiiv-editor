import type { UiNode } from "@viiiv/ui-tree";

export type Kind = "line" | "section";
export type Row = { id: number; kind: Kind; text: string };

export type PluginPanel = {
  plugin: string;
  tree: UiNode[] | null;
  error: string | null;
  isStopped: boolean;
  isBusy: boolean;
};
export type Panel = { ver: number; row: Row; plugins: PluginPanel[] };

export type SlotTarget =
  | { type: "text"; row: number }
  | { type: "plugin"; row: number; plugin: string; slot: string };

const PLUGIN_SLOT = /^plugin:(\d+):([^:]+):(.*)$/s;
const TEXT_SLOT = /^text:(\d+)$/;

export const textSlot = (row: number) => `text:${row}`;

// The slot of a plugin is unique only in its own tree.
export const scoped = (row: number, plugin: string, nodes: readonly UiNode[]) =>
  nodes.map((node) =>
    "slot" in node ? { ...node, slot: `plugin:${row}:${plugin}:${node.slot}` } : node,
  );

export function slotTarget(key: string): SlotTarget {
  const [, row, plugin, slot] = PLUGIN_SLOT.exec(key) ?? [];
  if (plugin !== undefined && slot !== undefined) {
    return { type: "plugin", row: Number(row), plugin, slot };
  }
  const [, text] = TEXT_SLOT.exec(key) ?? [];
  if (text === undefined) throw new Error(`not a slot: ${key}`);
  return { type: "text", row: Number(text) };
}

import { createRows, createSelection, createValue } from "@viiiv/client";
import { createSlots, type UiNode } from "@viiiv/ui-tree";

import { ipc, type Panel, type Row } from "./ipc";
import { tracer } from "./trace";

const PLUGIN_SLOT = /^plugin:(\d+):([^:]+):(.*)$/s;

const slotKey = (row: number, plugin: string, slot: string) => `plugin:${row}:${plugin}:${slot}`;

// The slot of a plugin is unique only in its own tree.
export const scoped = (row: number, plugin: string, nodes: readonly UiNode[]) =>
  nodes.map((node) => ("slot" in node ? { ...node, slot: slotKey(row, plugin, node.slot) } : node));

// A request during a load causes one more load, and all requests end with the last one.
function coalesce(load: () => Promise<void>) {
  let isStale = false;
  let loading: Promise<void> | null = null;

  // The flag is cleared in the same tick as the last check, so no request is lost.
  async function drain() {
    try {
      while (isStale) {
        isStale = false;
        try {
          await load();
        } catch (reason) {
          // A newer request decides the outcome.
          if (!isStale) throw reason;
        }
      }
    } finally {
      loading = null;
    }
  }

  return () => {
    isStale = true;
    loading ??= drain();
    return loading;
  };
}

export function createSession(generation: number, report: (reason: unknown) => void) {
  const writer = ipc.writer();
  const rows = createRows<Row>();
  const selection = createSelection();
  const panel = createValue<Panel | null>(null);
  const range = { current: { start: 0, count: 100 } };

  const loadRows = coalesce(async () => {
    const { start, count } = range.current;
    rows.load(await ipc.window(start, count));
  });

  const loadPanel = coalesce(async () => {
    const id = selection.get();
    const next = id === null ? null : await ipc.panel(id);
    if (selection.get() !== id) return;
    if (next === null) selection.select(null);
    panel.set(next);
  });

  const reload = async () => {
    await Promise.all([loadRows(), loadPanel()]);
  };

  const ownSlots = createSlots(async (key, value) => {
    const [, row, plugin, slot] = PLUGIN_SLOT.exec(key) ?? [];
    if (plugin === undefined || slot === undefined) {
      await writer.setText(Number(key.slice("text:".length)), value as string);
    } else {
      await writer.setSlot(Number(row), plugin, slot, value);
    }
    // The write is committed, so a failed reload must not mark the slot as rejected.
    await reload().catch(report);
  });

  return {
    generation,
    rows,
    selection,
    panel,
    range,
    slots: tracer?.slots(ownSlots) ?? ownSlots,
    reload,
    reloadPanel: () => loadPanel().catch(report),
    show(start: number, count: number) {
      range.current = { start, count };
      loadRows().catch(report);
    },
    // The old panel stays until the new one has arrived, however far away the row is.
    select(id: number) {
      if (selection.get() !== id) tracer?.frame("select");
      selection.select(id);
      loadPanel().catch(report);
    },
    act(row: number, plugin: string, action: string) {
      writer.act(row, plugin, action).then(loadPanel).catch(report);
    },
  };
}

export type Session = ReturnType<typeof createSession>;

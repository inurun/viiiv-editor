import {
  createEdits,
  createRows,
  createSelection,
  createValue,
  slotTarget,
  type Panel,
  type Row,
} from "@viiiv/client";

import { ipc } from "./ipc";
import { tracer } from "./trace";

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
  let ver = 0;

  const loadRows = coalesce(async () => {
    const { start, count } = range.current;
    const window = await ipc.window(start, count);
    ver = window.ver;
    rows.load(window);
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

  const seen = (row: number) => {
    const shown = panel.get();
    return shown?.row.id === row ? shown.ver : ver;
  };

  const seenIn = (key: string) => {
    const target = slotTarget(key);
    return target.type === "text" ? ver : seen(target.row);
  };

  const ownSlots = createEdits(seenIn, async (key, value, base) => {
    const target = slotTarget(key);
    if (target.type === "text") await writer.setText(target.row, value as string, base);
    else await writer.setSlot(target.row, target.plugin, target.slot, value, base);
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
    // What the person has seen of a row, its panel included.
    seen: (row: number) => Math.max(ver, seen(row)),
    follow: () => void reload().catch(report),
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
      writer.act(row, plugin, action, seen(row)).then(loadPanel).catch(report);
    },
  };
}

export type Session = ReturnType<typeof createSession>;

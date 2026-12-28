import {
  createEdits,
  createPeople,
  createRows,
  createSelection,
  createValue,
  slotTarget,
  type Panel,
  type Row,
  type ScriptKey,
  type Workspace,
} from "@viiiv/client";

import { coalesce } from "./coalesce";
import { scriptIpc } from "./ipc";
import { tracer } from "./trace";

// One Script of this PC on the screen.
export function createSession(at: ScriptKey) {
  const host = scriptIpc(at.scriptId);
  const rows = createRows<Row>();
  const selection = createSelection();
  const panel = createValue<Panel | null>(null);
  const people = createPeople();
  const waiting = createValue(0);
  const error = createValue("");
  let range = { start: 0, count: 100 };
  let ver = 0;

  const report = (reason: unknown) => error.set(String(reason));

  const loadRows = coalesce(async () => {
    const window = await host.window(range.start, range.count);
    ver = window.ver;
    rows.load(window);
  });

  const loadPanel = coalesce(async () => {
    const id = selection.get();
    const next = id === null ? null : await host.panel(id);
    if (selection.get() !== id) return;
    if (next === null) selection.select(null);
    panel.set(next);
  });

  const loadPeople = coalesce(async () => people.load(await host.people()));

  const reload = async () => {
    await Promise.all([loadRows(), loadPanel()]);
  };

  async function wait<T>(action: () => Promise<T>) {
    waiting.set(waiting.get() + 1);
    try {
      return await action();
    } finally {
      waiting.set(waiting.get() - 1);
    }
  }

  async function run(action: () => Promise<unknown>) {
    error.set("");
    try {
      await wait(action);
      await reload();
    } catch (reason) {
      report(reason);
    }
  }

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
    await wait(() =>
      target.type === "text"
        ? host.setText(target.row, value as string, base)
        : host.setSlot(target.row, target.plugin, target.slot, value, base),
    );
    // The write is committed, so a failed reload must not mark the slot as rejected.
    await reload().catch(report);
  });

  const workspace: Workspace = {
    at,
    rows,
    selection,
    panel,
    people,
    slots: tracer?.slots(ownSlots) ?? ownSlots,
    waiting,
    error,
    range: () => range,
    show(start, count) {
      range = { start, count };
      loadRows().catch(report);
    },
    // The old panel stays until the new one has arrived, however far away the row is.
    select(id) {
      if (selection.get() === id) return;
      tracer?.frame("select");
      selection.select(id);
      host.selectRow(id).catch(report);
      loadPanel().catch(report);
    },
    act: (row, plugin, action) => void run(() => host.act(row, plugin, action, seen(row))),
    insert: (after, kind) => void run(() => host.insertRow(after, kind, "")),
    remove: (row) => void run(() => host.deleteRow(row, Math.max(ver, seen(row)))),
    undo: () => void run(host.undo),
    redo: () => void run(host.redo),
    artifact: async (plugin, path) => new Uint8Array(await host.artifact(plugin, path)),
  };

  return {
    ...workspace,
    search: host.search,
    flush: () => void run(host.flush),
    async open() {
      await host.open((news) => {
        (news === "people" ? loadPeople() : reload()).catch(report);
      });
      await Promise.all([reload(), loadPeople()]);
    },
  };
}

export type Session = ReturnType<typeof createSession>;

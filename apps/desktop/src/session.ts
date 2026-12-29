import {
  createEdits,
  createHeld,
  createPanels,
  createPeople,
  createRows,
  createSelection,
  createValue,
  NO_HISTORY,
  sendTime,
  slotTarget,
  type Panel,
  type Row,
  type ScriptKey,
  type Surface,
  type SurfaceView,
  type Time,
  type Workspace,
} from "@viiiv/client";

import type { Slots, SlotValue } from "@viiiv/ui-tree";

import { coalesce } from "./coalesce";
import { scriptIpc } from "./ipc";
import { tracer } from "./trace";

// One Script of this PC on the screen.
export function createSession(at: ScriptKey) {
  const host = scriptIpc(at.scriptId);
  const rows = createRows<Row>();
  const selection = createSelection();
  const panels = createPanels(selection, () => void loadPanels().catch(report));
  const held = createHeld(() => void loadRows().catch(report));
  const people = createPeople();
  const waiting = createValue(0);
  const error = createValue("");
  const history = createValue(NO_HISTORY);
  let range = { start: 0, count: 100 };
  let ver = 0;

  const report = (reason: unknown) => error.set(String(reason));

  const loadRows = coalesce(async () => {
    const window = await host.window(range.start, range.count, held.take());
    ver = window.ver;
    history.set({ canUndo: window.canUndo, canRedo: window.canRedo });
    held.leave(window.gone);
    rows.load(window);
  });

  const loaders = new Map<Surface, () => Promise<void>>();

  // Each surface loads apart, so a plugin that does not answer holds up only its own.
  function loaderOf(surface: Surface) {
    const known = loaders.get(surface);
    if (known) return known;
    const isIts = (view: SurfaceView) => view.surface === surface;
    const loader = coalesce(async () => {
      const views = panels.take(surface);
      if (views.length === 0) return;
      try {
        const found = await host.panels(views);
        views.forEach((view, index) => receive(view, found[index] ?? null));
      } catch (reason) {
        panels.forget(isIts);
        throw reason;
      }
    });
    loaders.set(surface, loader);
    return loader;
  }

  function receive(view: SurfaceView, panel: Panel | null) {
    panels.receive(view, panel);
    if (panel !== null || view.row === null || view.row !== selection.get()) return;
    // The row is gone.
    selection.select(null);
    loadPanels().catch(report);
  }

  // The marks of the rows may be many, and nothing that a person does waits for them.
  async function loadPanels() {
    const surfaces = new Set(panels.wanted().map((view) => view.surface));
    if (surfaces.delete("line-row")) loaderOf("line-row")().catch(report);
    await Promise.all([...surfaces].map((surface) => loaderOf(surface)()));
  }

  const loadPeople = coalesce(async () => people.load(await host.people()));

  const reload = async () => {
    panels.forget();
    await Promise.all([loadRows(), loadPanels()]);
  };

  async function wait<T>(action: () => Promise<T>) {
    waiting.set(waiting.get() + 1);
    try {
      return await action();
    } finally {
      waiting.set(waiting.get() - 1);
    }
  }

  async function run<T>(action: () => Promise<T>) {
    error.set("");
    let result: T;
    try {
      result = await wait(action);
    } catch (reason) {
      report(reason);
      return null;
    }
    await reload().catch(report);
    return { result };
  }

  const seen = (view: SurfaceView) => panels.seen(view) ?? ver;

  const seenAll = (ids: readonly number[]) =>
    Math.max(ver, ...ids.map((id) => panels.seenRow(id) ?? 0));

  const seenIn = (key: string) => {
    const target = slotTarget(key);
    return target.type === "plugin" ? seen(target.view) : ver;
  };

  function write(key: string, value: SlotValue, base: number) {
    const target = slotTarget(key);
    if (target.type === "plugin") {
      return host.setSlot(target.view, target.plugin, target.slot, value, base);
    }
    const { row } = target;
    if (target.type === "text") return host.setText(row, value as string, base);
    const send = (time: Time) => host.setTime(row, time, base);
    return sendTime(ownSlots, { ...target, value }, rows.get(row)?.time, send);
  }

  const ownSlots: Slots = createEdits(seenIn, async (key, value, base) => {
    await wait(() => write(key, value, base));
    // The write is committed, so a failed reload must not mark the slot as rejected.
    await reload().catch(report);
  });

  const workspace: Workspace = {
    at,
    rows,
    selection,
    panels,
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
      loadPanels().catch(report);
    },
    act: (view, plugin, action) => void run(() => host.act(view, plugin, action, seen(view))),
    insert: async (after, kind, texts, like) =>
      (await run(() => host.insertRows(after, kind, texts, like)))?.result ?? null,
    remove: async (ids) => (await run(() => host.deleteRows(ids, seenAll(ids)))) !== null,
    duplicate: async (ids) => (await run(() => host.duplicateRows(ids, ver))) !== null,
    merge: async (ids) => (await run(() => host.mergeRows(ids, seenAll(ids)))) !== null,
    move: async (ids, after) => (await run(() => host.moveRows(ids, after, ver))) !== null,
    setSlots: async (where, ids, value) =>
      (await run(() => host.setSlots(where, ids, value, seenAll(ids)))) !== null,
    async texts(ids) {
      error.set("");
      return host.rowTexts(ids).catch((reason: unknown) => {
        report(reason);
        return null;
      });
    },
    hold: held.hold,
    history,
    undo: () => void run(host.undo),
    redo: () => void run(host.redo),
    artifact: async (plugin, path) => new Uint8Array(await host.artifact(plugin, path)),
  };

  return {
    ...workspace,
    search: host.search,
    outline: host.outline,
    replace: async (query: string, replacement: string) =>
      (await run(() => host.replaceText(query, replacement, ver))) !== null,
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

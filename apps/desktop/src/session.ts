import {
  createEdits,
  createHeld,
  createPanels,
  createPeople,
  createRows,
  createSelection,
  createValue,
  NO_HISTORY,
  NO_REVIEW,
  sendTime,
  slotTarget,
  type ExportView,
  type NotesList,
  type NotesQuery,
  type Panel,
  type Row,
  type ScriptKey,
  type Surface,
  type SurfaceView,
  type Time,
  type Workspace,
} from "@viiiv/client";
import { currentWords, textOf, type Text } from "@viiiv/i18n";

import type { Slots, SlotValue } from "@viiiv/ui-tree";

import { coalesce } from "./coalesce";
import { scriptIpc, type Voices } from "./ipc";
import { createPlayback } from "./script/playback";
import { tracer } from "./trace";
import { tell } from "./ui/Toaster";

const TIMELINE: SurfaceView = { surface: "bottom-panel", row: null };
const POSITION = "position";

function positionIn(panel: Panel<Text> | null) {
  for (const { plugin, tree } of panel?.plugins ?? []) {
    for (const node of tree ?? []) {
      if (node.kind === "slider" && node.slot === POSITION) return { plugin, ms: node.value };
    }
  }
  return null;
}

// One Script of this PC on the screen.
export function createSession(at: ScriptKey) {
  const host = scriptIpc(at.scriptId);
  const rows = createRows<Row>();
  const selection = createSelection();
  const panels = createPanels(selection, () => void loadPanels().catch(report));
  const held = createHeld(() => void loadRows().catch(report));
  const people = createPeople();
  const waiting = createValue(0);
  const error = createValue<Text>("");
  const history = createValue(NO_HISTORY);
  const review = createValue(NO_REVIEW);
  const notes = createValue<NotesList | null>(null);
  let listed: NotesQuery | null = null;
  // The export that was started last. Undefined until the Host has told.
  const exporting = createValue<ExportView | null | undefined>(undefined);
  const voices = createValue<Voices | null>(null);
  let listeners = 0;
  let range = { start: 0, count: 100 };
  let ver = 0;

  const report = (reason: unknown) => error.set(textOf(reason));

  const loadRows = coalesce(async () => {
    const window = await host.window(range.start, range.count, held.take());
    ver = window.ver;
    history.set({ canUndo: window.canUndo, canRedo: window.canRedo });
    exporting.set(window.export ?? null);
    review.set(window.review);
    held.leave(window.gone);
    rows.load(window);
  });

  const loadNotes = coalesce(async () => {
    const query = listed;
    const page = query && (await host.notes(query));
    if (listed !== null && page) notes.set({ ...page, query });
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

  function receive(view: SurfaceView, panel: Panel<Text> | null) {
    panels.receive(view, panel);
    const position = view.surface === TIMELINE.surface ? positionIn(panel) : null;
    if (position) playback.adopt(position.ms);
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

  // It may ask plugins about many lines, and nothing that a person does waits for it.
  const loadVoices = coalesce(async () => voices.set((await host.voices()) ?? null));
  const hearVoices = () => {
    if (listeners > 0) loadVoices().catch(() => voices.set(null));
  };

  const playback = createPlayback({
    heard: host.heard,
    async load({ plugin, artifact }) {
      try {
        return new Uint8Array(await host.artifact(plugin, artifact));
      } catch (reason) {
        // The Host counts it as missing from now on.
        hearVoices();
        throw reason;
      }
    },
    async save(ms) {
      // The Timeline may be closed.
      const panel = panels.get(TIMELINE) ?? (await host.panels([TIMELINE]))[0] ?? null;
      const position = positionIn(panel);
      if (!position) return;
      await host.setSlot(TIMELINE, position.plugin, POSITION, ms, ver);
      panels.forget((view) => view.surface === TIMELINE.surface);
      await loaderOf(TIMELINE.surface)();
    },
    report,
    onNothing() {
      const { nothingToPlay, nothingToPlayNote } = currentWords().shell;
      tell(nothingToPlay, nothingToPlayNote);
    },
  });

  const reload = async () => {
    panels.forget();
    hearVoices();
    await Promise.all([loadRows(), loadPanels(), loadNotes()]);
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
    act: (view, plugin, action) =>
      void run(async () => {
        const isAtPosition = view.surface === TIMELINE.surface && playback.isPlaying.get();
        if (isAtPosition) await playback.keep();
        await host.act(view, plugin, action, seen(view));
      }),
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
    review,
    notes,
    showNotes(query) {
      listed = query;
      loadNotes().catch(report);
      return () => {
        if (listed !== query) return;
        listed = null;
        notes.set(null);
      };
    },
    accept: async (chosen) => (await run(() => host.acceptNotes(chosen))) !== null,
    dismiss: async (chosen) => (await run(() => host.dismissNotes(chosen))) !== null,
    stopCheck: (plugin) => void run(() => host.stopCheck(plugin)),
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
    playback,
    exporting,
    voices,
    // Keeps up with the voices until the returned function is called.
    watchVoices() {
      listeners++;
      hearVoices();
      return () => void listeners--;
    },
    async updateVoices() {
      // What is being typed belongs to them.
      if (await ownSlots.commitAll()) await run(host.updateVoices);
    },
    stopVoices: () => void run(host.stopVoices),
    async open() {
      await host.open((news) => {
        (news === "people" ? loadPeople() : reload()).catch(report);
      });
      await Promise.all([reload(), loadPeople()]);
    },
  };
}

export type Session = ReturnType<typeof createSession>;

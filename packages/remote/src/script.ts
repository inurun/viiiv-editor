import {
  createEdits,
  createHeld,
  createPanels,
  createPeople,
  createPlayback,
  createRows,
  createSelection,
  createValue,
  isSameView,
  NO_HISTORY,
  NO_REVIEW,
  POSITION,
  positionIn,
  sendTime,
  slotTarget,
  TIMELINE,
  type ChosenNotes,
  type ExportView,
  type Heard,
  type Kind,
  type Match,
  type Notice,
  type NotesList,
  type NotesPage,
  type NotesQuery,
  type Panel,
  type Person,
  type Review,
  type Row,
  type ScriptKey,
  type ScriptText,
  type Speaker,
  type Surface,
  type SurfaceView,
  type TextPreview,
  type Time,
  type Voices,
  type Workspace,
} from "@viiiv/client";
import { currentWords, everywhere, textOf, type Text } from "@viiiv/i18n";
import type { Slots, SlotValue } from "@viiiv/ui-tree";

import { encode, MAX_REQUEST_BYTES } from "./channel.ts";

const TOO_LARGE = everywhere((t) => t.remote.tooLarge);
const TEXT_TOO_LARGE = everywhere((t) => t.asText.tooLarge);
// More than what a request has besides its text.
const REQUEST_HEAD_BYTES = 1024;
const FIRST_RANGE = { start: 0, count: 100 };

// Shows of one connection. The Host tells how many it has answered.
export function createShows() {
  const rows = new Map<number, number | null>();
  let sent = 0;
  let answered = 0;
  return {
    isWaiting: () => sent > answered,
    add(row: number | null) {
      rows.set(++sent, row);
      return sent;
    },
    // The row outside the window that the Host counts as shown, until it answers a later show.
    answer(count: number) {
      for (; answered < count; answered++) rows.delete(answered);
      return rows.get(count) ?? null;
    },
  };
}

export type Shows = ReturnType<typeof createShows>;

export type RowsMessage = {
  type: "rows";
  at: ScriptKey;
  shows: number;
  ver: number;
  start: number;
  total: number;
  ids: number[] | null;
  rows: Row[];
  // Rows that were held and are not in the Script anymore.
  gone: number[];
  canUndo: boolean;
  canRedo: boolean;
  // These are missing if the Host is older than this device.
  review?: Review;
  export?: ExportView | null;
  notices?: readonly Notice[];
};
export type VoicesMessage = { type: "voices"; at: ScriptKey; voices: Voices };
export type NotesMessage = {
  type: "notes";
  at: ScriptKey;
  query: NotesQuery;
  page: NotesPage;
};
export type PanelMessage = {
  type: "panel";
  at: ScriptKey;
  view: SurfaceView;
  panel: Panel<Text> | null;
};
// Every panel that was asked for and did not come again is the same at `ver`.
export type CurrentMessage = { type: "current"; at: ScriptKey; ver: number };
export type PeopleMessage = { type: "people"; at: ScriptKey; people: Person[] };
export type ReplyMessage = {
  type: "reply";
  client: string;
  seq: number;
  error: Text | null;
  // The last row of an insertion.
  inserted?: number;
};

type Action =
  | { type: "setText"; row: number; text: string }
  | { type: "setTime"; row: number; time: Time }
  | { type: "insert"; after: number | null; kind: Kind; texts: readonly string[]; like?: number }
  | { type: "duplicate" | "merge"; rows: readonly number[] }
  | { type: "move"; rows: readonly number[]; after: number | null }
  | { type: "delete"; rows: readonly number[] }
  | { type: "replace"; query: string; replacement: string }
  | { type: "applyText"; text: string }
  | { type: "undo" }
  | { type: "redo" }
  | { type: "accept" | "dismiss"; chosen: ChosenNotes }
  | { type: "stopCheck"; plugin: string }
  | { type: "act"; plugin: string; view: SurfaceView; action: string }
  | { type: "setSlot"; plugin: string; view: SurfaceView; slot: string; value: SlotValue }
  | {
      type: "setSlots";
      plugin: string;
      surface: Surface;
      rows: readonly number[];
      slot: string;
      value: SlotValue;
    };

type Request = {
  seq: number;
  base: number;
  action: Action;
  resolve: (inserted: number | null) => void;
  reject: (reason: Text) => void;
};

// `ver` is missing if the Host is older than this device.
export type Found = { ver?: number; matches: readonly Match[] };

// What a device asks once.
export type Question =
  | { type: "outline"; at: ScriptKey }
  | { type: "texts"; at: ScriptKey; rows: readonly number[] }
  | { type: "scriptText"; at: ScriptKey }
  | { type: "previewText"; at: ScriptKey; text: string; base: number }
  | { type: "heard"; at: ScriptKey; row: number | null; ms: number }
  | { type: "updateVoices"; at: ScriptKey; client: string }
  | { type: "stopVoices"; at: ScriptKey }
  | { type: "scripts"; project: string; query: string }
  | { type: "renameScript"; at: ScriptKey; to: string }
  | { type: "deleteScript"; at: ScriptKey }
  | { type: "renameProject"; project: string; name: string }
  | { type: "assets"; project: string };

export type Ask = <T>(about: Question) => Promise<T>;

export type Script = ReturnType<typeof createScript>;

function checkText(text: string) {
  if (encode(text).length > MAX_REQUEST_BYTES - REQUEST_HEAD_BYTES) throw TEXT_TOO_LARGE;
}

// The device side of spec/sync.qnt for one opening of a Script.
export function createScript({
  at,
  client,
  send,
  artifact,
  search,
  ask,
  speaker,
  shows,
  wrapSlots = (slots) => slots,
  measure = (_, run) => run(),
}: {
  at: ScriptKey;
  // Tells this counter of requests from every other one.
  client: string;
  send: (message: unknown) => void;
  artifact: (at: ScriptKey, plugin: string, path: string) => Promise<Uint8Array>;
  search: (at: ScriptKey, query: string) => Promise<Found>;
  ask: Ask;
  speaker: Speaker;
  shows: () => Shows;
  wrapSlots?: (slots: Slots) => Slots;
  measure?: <T>(action: string, run: () => Promise<T>) => Promise<T>;
}) {
  const rows = createRows<Row>();
  const selection = createSelection();
  const panels = createPanels(selection, () => {
    if (isShown && !shows().isWaiting() && hasOtherViews()) show();
  });
  const held = createHeld(() => {
    if (isShown && !shows().isWaiting()) show();
  });
  const people = createPeople();
  const waiting = createValue(0);
  const error = createValue<Text>("");
  const history = createValue(NO_HISTORY);
  const review = createValue(NO_REVIEW);
  const notes = createValue<NotesList | null>(null);
  const exporting = createValue<ExportView | null | undefined>(undefined);
  const notices = createValue<readonly Notice[]>([]);
  const voices = createValue<Voices | null>(null);
  const pending: Request[] = [];
  let ver = 0;
  // Rows that a person has found are newer than `ver`, which only follows the loaded ones.
  let foundVer = 0;
  let foundRows: ReadonlySet<number> = new Set();
  let seq = 0;
  let range = FIRST_RANGE;
  // What the last Show asked for.
  let asked = range;
  let views: readonly SurfaceView[] = [];
  let listed: NotesQuery | null = null;
  let askedNotes: NotesQuery | null = null;
  let listeners = 0;
  let isHearing = false;
  // The first Show of this opening on this connection. Answers to earlier ones are not for it.
  let first = 0;
  // The Host shows a device only one Script, so nothing is asked for one that was left.
  let isShown = false;

  function hasOtherViews() {
    const wanted = panels.wanted();
    return (
      wanted.length !== views.length || !wanted.every((view, i) => isSameView(view, views[i]!))
    );
  }

  function show() {
    asked = range;
    askedNotes = listed;
    isHearing = listeners > 0;
    views = panels.wanted();
    const row = selection.get();
    const number = shows().add(row);
    const query = listed && { notes: listed };
    send({
      type: "show",
      at,
      client,
      ...range,
      row,
      held: held.take(),
      views,
      ...query,
      hears: isHearing,
    });
    return number;
  }

  const refresh = () => {
    if (isShown && !shows().isWaiting()) show();
  };

  const isAnsweredBy = (count: number) => count >= first;

  function messageOf({ seq: own, base, action }: Request) {
    const settled = (pending[0]?.seq ?? own) - 1;
    return { type: "request", at, client, seq: own, settled, base, action };
  }

  const transmit = (made: Request) => send(messageOf(made));

  function request(action: Action, base: number) {
    const run = () =>
      new Promise<number | null>((resolve, reject) => {
        const made = { seq: seq + 1, base, action, resolve, reject };
        // It would end the connection now and again each time it is repeated.
        if (encode(messageOf(made)).length > MAX_REQUEST_BYTES) return reject(TOO_LARGE);
        seq = made.seq;
        pending.push(made);
        waiting.set(pending.length);
        transmit(made);
      });
    return measure(action.type, run);
  }

  async function attempt(action: Action, base: number) {
    error.set("");
    try {
      return { inserted: await request(action, base) };
    } catch (reason) {
      error.set(textOf(reason));
      return null;
    }
  }

  const seen = (view: SurfaceView) => panels.seen(view) ?? ver;
  const seenAll = (of: readonly number[]) =>
    Math.max(ver, ...of.map((row) => panels.seenRow(row) ?? 0));

  async function write(key: string, value: SlotValue, base: number) {
    const target = slotTarget(key);
    if (target.type === "plugin") {
      await request({ ...target, type: "setSlot", value }, base);
      return;
    }
    const { row } = target;
    if (target.type === "text") {
      await request({ type: "setText", row, text: value as string }, base);
      return;
    }
    await sendTime(ownSlots, { ...target, value }, rows.get(row)?.time, async (time) => {
      await request({ type: "setTime", row, time }, base);
    });
  }

  const ownSlots: Slots = createEdits((key) => {
    const target = slotTarget(key);
    if (target.type === "plugin") return seen(target.view);
    const isOnlyFound = !rows.get(target.row) && foundRows.has(target.row);
    return isOnlyFound ? Math.max(ver, foundVer) : ver;
  }, write);
  const slots = wrapSlots(ownSlots);

  const report = (reason: unknown) => {
    error.set("");
    error.set(textOf(reason));
  };

  const playback = createPlayback({
    ...speaker,
    heard: (row, ms) => ask<Heard>({ type: "heard", at, row, ms }),
    load: (voice) => artifact(at, voice.plugin, voice.artifact),
    async save(ms) {
      const position = positionIn(panels.get(TIMELINE));
      if (!position) return;
      const { plugin } = position;
      await request(
        { type: "setSlot", plugin, view: TIMELINE, slot: POSITION, value: ms },
        seen(TIMELINE),
      );
    },
    report,
  });

  const workspace: Workspace = {
    at,
    rows,
    selection,
    panels,
    people,
    slots,
    waiting,
    error,
    range: () => range,
    show(start, count) {
      range = { start, count };
      // One request at a time, so that a fast scroll skips what it has already passed.
      if (!shows().isWaiting()) show();
    },
    select(row) {
      if (row === selection.get()) return;
      selection.select(row);
      show();
    },
    async act(view, plugin, action) {
      const isAtPosition = view.surface === TIMELINE.surface && playback.isPlaying.get();
      if (isAtPosition) await playback.keep();
      await attempt({ type: "act", plugin, view, action }, seen(view));
    },
    async insert(after, kind, texts, like) {
      const action = { type: "insert", after, kind, texts, ...(like && { like }) } as const;
      const done = await attempt(action, ver);
      return done?.inserted ?? null;
    },
    async remove(removed) {
      return (await attempt({ type: "delete", rows: removed }, seenAll(removed))) !== null;
    },
    duplicate: async (chosen) => (await attempt({ type: "duplicate", rows: chosen }, ver)) !== null,
    merge: async (chosen) =>
      (await attempt({ type: "merge", rows: chosen }, seenAll(chosen))) !== null,
    move: async (chosen, after) =>
      (await attempt({ type: "move", rows: chosen, after }, ver)) !== null,
    setSlots: async (where, chosen, value) =>
      (await attempt({ ...where, type: "setSlots", rows: chosen, value }, seenAll(chosen))) !==
      null,
    async search(query) {
      const found = await search(at, query);
      foundVer = found.ver ?? 0;
      foundRows = new Set(found.matches.map(({ id }) => id));
      return found.matches;
    },
    replace: async (query, replacement) =>
      (await attempt({ type: "replace", query, replacement }, Math.max(ver, foundVer))) !== null,
    async scriptText() {
      // What is being typed belongs to it.
      await ownSlots.commitAll();
      const found = await ask<ScriptText>({ type: "scriptText", at });
      // Nobody writes for long what cannot be sent back.
      checkText(currentWords().say(found.text));
      return found;
    },
    async previewText(text, base) {
      checkText(text);
      return ask<TextPreview>({ type: "previewText", at, text, base });
    },
    async applyText(text, base) {
      checkText(text);
      await request({ type: "applyText", text }, base);
    },
    async texts(chosen) {
      const wanted = new Set(chosen);
      const found = rows.view().ids.filter((id) => wanted.has(id));
      if (found.length === wanted.size) return found.map((id) => rows.get(id)!.text);
      try {
        return await ask<string[]>({ type: "texts", at, rows: chosen });
      } catch (reason) {
        report(reason);
        return null;
      }
    },
    outline: () => ask<Match[]>({ type: "outline", at }),
    review,
    notes,
    showNotes(query) {
      listed = query;
      refresh();
      return () => {
        if (listed !== query) return;
        listed = null;
        notes.set(null);
        refresh();
      };
    },
    accept: async (chosen) => (await attempt({ type: "accept", chosen }, ver)) !== null,
    dismiss: async (chosen) => (await attempt({ type: "dismiss", chosen }, ver)) !== null,
    stopCheck: (plugin) => void attempt({ type: "stopCheck", plugin }, ver),
    hold: held.hold,
    history,
    undo: () => void attempt({ type: "undo" }, ver),
    redo: () => void attempt({ type: "redo" }, ver),
    exporting,
    notices,
    playback,
    voices,
    watchVoices() {
      listeners++;
      // The playback goes on from where the Timeline is, also while nothing shows it.
      const release = panels.subscribe(TIMELINE, () => {});
      refresh();
      return () => {
        listeners--;
        release();
      };
    },
    async updateVoices() {
      // What is being typed belongs to them.
      if (!(await ownSlots.commitAll())) return;
      await ask({ type: "updateVoices", at, client }).catch(report);
    },
    stopVoices: () => void ask({ type: "stopVoices", at }).catch(report),
    artifact: (plugin, path) => artifact(at, plugin, path),
  };

  return {
    client,
    workspace,
    isAnsweredBy,
    isSettled: () => pending.length === 0,
    // Asks for everything, at first and again on every new connection.
    open() {
      isShown = true;
      first = show();
    },
    leave() {
      isShown = false;
    },
    // Repeats what may not have arrived.
    repeat: () => pending.forEach(transmit),
    // Returns whether they are for this opening.
    receiveRows(message: RowsMessage) {
      if (!isAnsweredBy(message.shows)) return false;
      const news = new Map(message.rows.map((row) => [row.id, row]));
      const find = (row: number) => news.get(row) ?? rows.get(row);
      const ids = message.ids ?? rows.view().ids;
      const found = ids.map(find).filter((row) => row !== undefined);
      if (found.length !== ids.length) throw new Error("the Host sent an unknown row");
      const pinned = new Set([shows().answer(message.shows), selection.get()]);
      ver = message.ver;
      history.set({ canUndo: message.canUndo, canRedo: message.canRedo });
      review.set(message.review ?? NO_REVIEW);
      exporting.set(message.export ?? null);
      notices.set(message.notices ?? []);
      held.leave(message.gone);
      rows.load({
        start: message.start,
        total: message.total,
        rows: found,
        pinned: [...pinned].flatMap((row) => (row === null ? [] : (find(row) ?? []))),
      });
      const isBehind =
        asked !== range ||
        askedNotes !== listed ||
        isHearing !== listeners > 0 ||
        hasOtherViews() ||
        held.hasNew();
      if (!shows().isWaiting() && isBehind) show();
      return true;
    },
    receivePanel(message: PanelMessage) {
      const { view, panel } = message;
      panels.receive(view, panel);
      const position = view.surface === TIMELINE.surface ? positionIn(panel) : null;
      if (position) playback.adopt(position.ms);
      const isGone = panel === null && view.row !== null && view.row === selection.get();
      if (!isGone) return;
      selection.select(null);
      show();
    },
    receiveNotes({ query, page }: NotesMessage) {
      if (listed !== null) notes.set({ ...page, query });
    },
    receiveVoices: (message: VoicesMessage) => voices.set(message.voices),
    receiveCurrent: (message: CurrentMessage) => panels.confirm(message.ver),
    receivePeople: (message: PeopleMessage) => people.load(message.people),
    receiveReply(message: ReplyMessage) {
      const found = pending.findIndex((made) => made.seq === message.seq);
      if (found < 0) return;
      const [answered] = pending.splice(found, 1);
      waiting.set(pending.length);
      if (message.error === null) answered?.resolve(message.inserted ?? null);
      else answered?.reject(message.error);
    },
    close(reason: Text) {
      for (const made of pending.splice(0)) made.reject(reason);
      waiting.set(0);
    },
  };
}

import {
  createEdits,
  createPeople,
  createRows,
  createSelection,
  createValue,
  isSameView,
  slotTarget,
  type Kind,
  type Panel,
  type Person,
  type Row,
  type ScriptKey,
  type Surface,
  type SurfaceView,
  type Workspace,
} from "@viiiv/client";
import type { Slots, SlotValue } from "@viiiv/ui-tree";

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
};
export type PanelMessage = {
  type: "panel";
  at: ScriptKey;
  view: SurfaceView;
  panel: Panel | null;
};
export type PeopleMessage = { type: "people"; at: ScriptKey; people: Person[] };
export type ReplyMessage = { type: "reply"; client: string; seq: number; error: string | null };

type Action =
  | { type: "setText"; row: number; text: string }
  | { type: "insert"; after: number | null; kind: Kind; text: string }
  | { type: "delete"; row: number }
  | { type: "undo" }
  | { type: "redo" }
  | { type: "act"; plugin: string; view: SurfaceView; action: string }
  | { type: "setSlot"; plugin: string; view: SurfaceView; slot: string; value: SlotValue };

type Request = {
  seq: number;
  base: number;
  action: Action;
  resolve: () => void;
  reject: (reason: string) => void;
};

export type Script = ReturnType<typeof createScript>;

// The device side of spec/sync.qnt for one opening of a Script.
export function createScript({
  at,
  client,
  send,
  artifact,
  shows,
  wrapSlots = (slots) => slots,
  measure = (_, run) => run(),
}: {
  at: ScriptKey;
  // Tells this counter of requests from every other one.
  client: string;
  send: (message: unknown) => void;
  artifact: (at: ScriptKey, plugin: string, path: string) => Promise<Uint8Array>;
  shows: () => Shows;
  wrapSlots?: (slots: Slots) => Slots;
  measure?: (action: string, run: () => Promise<void>) => Promise<void>;
}) {
  const rows = createRows<Row>();
  const selection = createSelection();
  const surface = createValue<Surface>("inspector");
  const panel = createValue<Panel | null>(null);
  const people = createPeople();
  const waiting = createValue(0);
  const error = createValue("");
  const pending: Request[] = [];
  let ver = 0;
  let seq = 0;
  let range = FIRST_RANGE;
  // What the last Show asked for.
  let asked = range;
  // The first Show of this opening on this connection. Answers to earlier ones are not for it.
  let first = 0;

  const viewed = (): SurfaceView => ({ surface: surface.get(), row: selection.get() });

  function show() {
    asked = range;
    const number = shows().add(selection.get());
    send({ type: "show", at, ...range, view: viewed() });
    return number;
  }

  const isAnsweredBy = (count: number) => count >= first;

  function transmit({ seq: own, base, action }: Request) {
    const settled = (pending[0]?.seq ?? own) - 1;
    send({ type: "request", at, client, seq: own, settled, base, action });
  }

  function request(action: Action, base: number) {
    const run = () =>
      new Promise<void>((resolve, reject) => {
        const made = { seq: ++seq, base, action, resolve, reject };
        pending.push(made);
        waiting.set(pending.length);
        transmit(made);
      });
    return measure(action.type, run);
  }

  function attempt(action: Action, base: number) {
    error.set("");
    request(action, base).catch((reason) => error.set(String(reason)));
  }

  const seen = (view: SurfaceView) => {
    const shown = panel.get();
    return shown && isSameView(shown.view, view) ? shown.ver : ver;
  };

  const seenRow = (row: number) => {
    const shown = panel.get();
    return shown?.row?.id === row ? shown.ver : ver;
  };

  const ownSlots = createEdits(
    (key) => {
      const target = slotTarget(key);
      return target.type === "text" ? ver : seen(target.view);
    },
    (key, value, base) => {
      const target = slotTarget(key);
      const action: Action =
        target.type === "text"
          ? { type: "setText", row: target.row, text: value as string }
          : { ...target, type: "setSlot", value };
      return request(action, base);
    },
  );
  const slots = wrapSlots(ownSlots);

  const workspace: Workspace = {
    at,
    rows,
    selection,
    surface,
    panel,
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
    look(next) {
      if (next === surface.get()) return;
      surface.set(next);
      show();
    },
    act: (view, plugin, action) => attempt({ type: "act", plugin, view, action }, seen(view)),
    insert: (after, kind) => attempt({ type: "insert", after, kind, text: "" }, ver),
    remove: (row) => attempt({ type: "delete", row }, Math.max(ver, seenRow(row))),
    undo: () => attempt({ type: "undo" }, ver),
    redo: () => attempt({ type: "redo" }, ver),
    artifact: (plugin, path) => artifact(at, plugin, path),
  };

  return {
    client,
    workspace,
    isAnsweredBy,
    isSettled: () => pending.length === 0,
    // Asks for everything, at first and again on every new connection.
    open() {
      first = show();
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
      rows.load({
        start: message.start,
        total: message.total,
        rows: found,
        pinned: [...pinned].flatMap((row) => (row === null ? [] : (find(row) ?? []))),
      });
      if (!shows().isWaiting() && asked !== range) show();
      return true;
    },
    receivePanel(message: PanelMessage) {
      if (!isSameView(message.view, viewed())) return;
      panel.set(message.panel);
      if (message.panel !== null) return;
      // The row is gone. Other surfaces than the inspector are there without one.
      selection.select(null);
      if (surface.get() !== "inspector") show();
    },
    receivePeople: (message: PeopleMessage) => people.load(message.people),
    receiveReply(message: ReplyMessage) {
      const found = pending.findIndex((made) => made.seq === message.seq);
      if (found < 0) return;
      const [answered] = pending.splice(found, 1);
      waiting.set(pending.length);
      if (message.error === null) answered?.resolve();
      else answered?.reject(message.error);
    },
    close(reason: string) {
      for (const made of pending.splice(0)) made.reject(reason);
      waiting.set(0);
    },
  };
}

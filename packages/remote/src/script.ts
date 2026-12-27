import {
  createEdits,
  createRows,
  createSelection,
  createValue,
  slotTarget,
  type Kind,
  type Panel,
  type Row,
} from "@viiiv/client";
import type { Slots, SlotValue } from "@viiiv/ui-tree";

import type { Workspace } from "./workspace.ts";

const FIRST_RANGE = { start: 0, count: 100 };
export const FIRST_SHOW = { type: "show", ...FIRST_RANGE, row: null };

// Shows of one connection. The Host tells how many it has answered.
export function createShows() {
  const rows = new Map<number, number | null>();
  let sent = 0;
  let answered = 0;
  return {
    isWaiting: () => sent > answered,
    add: (row: number | null) => void rows.set(++sent, row),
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
  script: string | null;
  shows: number;
  ver: number;
  start: number;
  total: number;
  ids: number[] | null;
  rows: Row[];
};
export type PanelMessage = { type: "panel"; script: string; row: number; panel: Panel | null };
export type ReplyMessage = { type: "reply"; client: string; seq: number; error: string | null };

type Action =
  | { type: "setText"; row: number; text: string }
  | { type: "insert"; after: number | null; kind: Kind; text: string }
  | { type: "delete"; row: number }
  | { type: "undo" }
  | { type: "redo" }
  | { type: "act"; plugin: string; row: number; action: string }
  | { type: "setSlot"; plugin: string; row: number; slot: string; value: SlotValue };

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
  id,
  client,
  send,
  artifact,
  shows,
  wrapSlots = (slots) => slots,
  measure = (_, run) => run(),
}: {
  id: string;
  // Tells this counter of requests from every other one.
  client: string;
  send: (message: unknown) => void;
  artifact: Workspace["artifact"];
  shows: () => Shows;
  wrapSlots?: (slots: Slots) => Slots;
  measure?: (action: string, run: () => Promise<void>) => Promise<void>;
}) {
  const rows = createRows<Row>();
  const selection = createSelection();
  const panel = createValue<Panel | null>(null);
  const waiting = createValue(0);
  const error = createValue("");
  const pending: Request[] = [];
  let ver = 0;
  let seq = 0;
  let range = FIRST_RANGE;
  // What the last Show asked for.
  let asked = range;

  function show() {
    shows().add(selection.get());
    asked = range;
    send({ type: "show", ...range, row: selection.get() });
  }

  function transmit({ seq: own, base, action }: Request) {
    const settled = (pending[0]?.seq ?? own) - 1;
    send({ type: "request", script: id, client, seq: own, settled, base, action });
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

  const seen = (row: number) => {
    const shown = panel.get();
    return shown?.row.id === row ? shown.ver : ver;
  };

  const ownSlots = createEdits(
    (key) => {
      const target = slotTarget(key);
      return target.type === "text" ? ver : seen(target.row);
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
    id,
    rows,
    selection,
    panel,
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
    act: (row, plugin, action) => attempt({ type: "act", plugin, row, action }, seen(row)),
    insert: (after, kind) => attempt({ type: "insert", after, kind, text: "" }, ver),
    remove: (row) => attempt({ type: "delete", row }, Math.max(ver, seen(row))),
    undo: () => attempt({ type: "undo" }, ver),
    redo: () => attempt({ type: "redo" }, ver),
    artifact,
  };

  return {
    id,
    workspace,
    show,
    // Asks for everything again on a new connection and repeats what may not have arrived.
    resume() {
      show();
      pending.forEach(transmit);
    },
    receiveRows(message: RowsMessage) {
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
    },
    receivePanel(message: PanelMessage) {
      if (message.row !== selection.get()) return;
      if (message.panel === null) selection.select(null);
      panel.set(message.panel);
    },
    receiveReply(message: ReplyMessage) {
      const at = pending.findIndex((made) => made.seq === message.seq);
      if (message.client !== client || at < 0) return;
      const [answered] = pending.splice(at, 1);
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

import { createListeners } from "@viiiv/ui-tree";

import { isSame } from "./same.ts";

export type RowSource<R> = {
  get: (id: number) => R | undefined;
  subscribe: (id: number, listener: () => void) => () => void;
};

export type View = { start: number; total: number; ids: readonly number[] };

// `pinned` is a row that stays available outside the window, such as the selected one.
type Loaded<R> = { start: number; total: number; rows: readonly R[]; pinned?: R | undefined };

// Holds only the rows of the loaded window, so memory does not grow with the Script.
export function createRows<R extends { id: number }>() {
  let rows = new Map<number, R>();
  let view: View = { start: 0, total: 0, ids: [] };
  const rowListeners = createListeners<number>();
  const viewListeners = createListeners<null>();

  return {
    get: (id: number) => rows.get(id),
    subscribe: rowListeners.subscribe,
    view: () => view,
    subscribeView: (listener: () => void) => viewListeners.subscribe(null, listener),
    load(loaded: Loaded<R>) {
      const previous = rows;
      const changed: number[] = [];
      rows = new Map();
      for (const row of loaded.pinned ? [...loaded.rows, loaded.pinned] : loaded.rows) {
        if (rows.has(row.id)) continue;
        const old = previous.get(row.id);
        const isUnchanged = old !== undefined && isSame(old, row);
        rows.set(row.id, isUnchanged ? old : row);
        if (!isUnchanged) changed.push(row.id);
      }

      const ids = loaded.rows.map((row) => row.id);
      const isSameView =
        view.start === loaded.start && view.total === loaded.total && isSame(view.ids, ids);
      if (!isSameView) view = { start: loaded.start, total: loaded.total, ids };

      changed.forEach(rowListeners.notify);
      if (!isSameView) viewListeners.notify(null);
    },
  };
}

export type Rows<R extends { id: number }> = ReturnType<typeof createRows<R>>;

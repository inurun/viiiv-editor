import { createListeners } from "@viiiv/ui-tree";

export type RowSource<R> = {
  get: (id: number) => R | undefined;
  subscribe: (id: number, listener: () => void) => () => void;
};

export type View = { start: number; total: number; ids: readonly number[] };

type Loaded<R> = { start: number; total: number; rows: readonly R[] };

function isSame(a: unknown, b: unknown): boolean {
  if (Object.is(a, b)) return true;
  if (typeof a !== "object" || typeof b !== "object" || a === null || b === null) return false;
  const keys = Object.keys(a);
  return (
    keys.length === Object.keys(b).length &&
    keys.every((key) => isSame(a[key as keyof typeof a], b[key as keyof typeof b]))
  );
}

// Holds only the rows of the loaded window and the pinned row, so memory does not grow with the Script.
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
    load(loaded: Loaded<R>, pinned?: { id: number; row: R | null }) {
      const previous = rows;
      const changed: number[] = [];
      rows = new Map();
      const keep = (row: R) => {
        const old = previous.get(row.id);
        const isUnchanged = old !== undefined && isSame(old, row);
        rows.set(row.id, isUnchanged ? old : row);
        if (!isUnchanged) changed.push(row.id);
      };
      loaded.rows.forEach(keep);
      if (pinned?.row) keep(pinned.row);
      else if (pinned && previous.has(pinned.id) && !rows.has(pinned.id)) changed.push(pinned.id);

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

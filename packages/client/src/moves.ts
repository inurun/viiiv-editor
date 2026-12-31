import { createListeners } from "@viiiv/ui-tree";
import { useSyncExternalStore } from "react";

import type { View } from "./rows.ts";
import { createValue } from "./value.ts";
import { TOP } from "./workspace.ts";

// The loaded rows as they would be. `after` may be one of the moved rows, and they are gathered there.
export function arrange(
  { ids }: Pick<View, "ids">,
  moved: ReadonlySet<number>,
  after: number,
): readonly number[] {
  let at = after === TOP ? -1 : ids.indexOf(after);
  while (at >= 0 && moved.has(ids[at]!)) at--;
  const rest = ids.filter((id) => !moved.has(id));
  const place = at < 0 ? 0 : rest.indexOf(ids[at]!) + 1;
  return [...rest.slice(0, place), ...ids.filter((id) => moved.has(id)), ...rest.slice(place)];
}

export function isInPlace(view: View, moved: ReadonlySet<number>, after: number) {
  const next = arrange(view, moved, after);
  const areLoaded = [...moved].every((id) => view.ids.includes(id));
  return areLoaded && next.every((id, at) => id === view.ids[at]);
}

// What the rows go below to pass one other row. Null at the end of the Script.
export function neighbour({ start, ids }: View, moved: readonly number[], by: -1 | 1) {
  const places = moved.map((id) => ids.indexOf(id)).filter((at) => at >= 0);
  if (places.length === 0) return null;
  if (by > 0) return ids[Math.max(...places) + 1] ?? null;
  const first = Math.min(...places);
  if (first === 1 && start === 0) return TOP;
  return ids[first - 2] ?? null;
}

// The rows that a person drags. Only those are rendered as it begins and ends.
export function createMoves() {
  let moved: ReadonlySet<number> = new Set();
  const rowListeners = createListeners<number>();
  return {
    // How far below the start of the list they would land. Null if nowhere.
    line: createValue<number | null>(null),
    has: (id: number) => moved.has(id),
    subscribeRow: rowListeners.subscribe,
    set(ids: readonly number[]) {
      const before = moved;
      moved = new Set(ids);
      for (const id of new Set([...before, ...moved])) {
        if (before.has(id) !== moved.has(id)) rowListeners.notify(id);
      }
    },
  };
}

export type Moves = ReturnType<typeof createMoves>;

export const useIsMoving = (moves: Moves, id: number) =>
  useSyncExternalStore(
    (listener) => moves.subscribeRow(id, listener),
    () => moves.has(id),
  );

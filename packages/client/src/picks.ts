import { createListeners } from "@viiiv/ui-tree";
import { useSyncExternalStore } from "react";

import type { Row } from "./panel.ts";
import { formatClock } from "./time.ts";

type Keys = { shiftKey: boolean };

// The rows that a person has marked to change together. Apart from the selection, which the others see.
export function createPicks() {
  let picked: readonly number[] = [];
  let marked: ReadonlySet<number> = new Set();
  let last: number | null = null;
  const rowListeners = createListeners<number>();
  const listeners = createListeners<null>();

  function set(next: readonly number[]) {
    const [before, after] = [marked, new Set(next)];
    [picked, marked] = [next, after];
    for (const id of before) if (!after.has(id)) rowListeners.notify(id);
    for (const id of after) if (!before.has(id)) rowListeners.notify(id);
    listeners.notify(null);
  }

  return {
    all: () => picked,
    subscribe: (listener: () => void) => listeners.subscribe(null, listener),
    has: (id: number) => marked.has(id),
    subscribeRow: rowListeners.subscribe,
    // Shift reaches from the last one within `ids`, which are the loaded rows.
    press(id: number, { shiftKey }: Keys, ids: readonly number[]) {
      const [from, to] = [last === null ? -1 : ids.indexOf(last), ids.indexOf(id)];
      last = id;
      if (shiftKey && from >= 0 && to >= 0) {
        const range = ids.slice(Math.min(from, to), Math.max(from, to) + 1);
        return set([...new Set([...picked, ...range])]);
      }
      set(marked.has(id) ? picked.filter((other) => other !== id) : [...picked, id]);
    },
    // Those that are gone are not marked anymore.
    leave(gone: ReadonlySet<number>) {
      if (picked.some((id) => gone.has(id))) set(picked.filter((id) => !gone.has(id)));
    },
    clear() {
      last = null;
      if (picked.length > 0) set([]);
    },
  };
}

export type Picks = ReturnType<typeof createPicks>;

export const usePicks = (picks: Picks) => useSyncExternalStore(picks.subscribe, picks.all);

export const useIsPicked = (picks: Picks, id: number) =>
  useSyncExternalStore(
    (listener) => picks.subscribeRow(id, listener),
    () => picks.has(id),
  );

// From the first start to the last end. Null if a row is not loaded or none has a time.
export function describeRange(rows: readonly (Row | undefined)[]) {
  if (rows.includes(undefined)) return null;
  const starts = rows.flatMap((row) => row?.time?.startMs ?? []);
  const ends = rows.flatMap((row) => row?.time?.endMs ?? []);
  if (starts.length === 0 || ends.length === 0) return null;
  const [start, end] = [Math.min(...starts), Math.max(...ends)];
  return end < start ? null : `${formatClock(start)} – ${formatClock(end)}`;
}

export const canMerge = (rows: readonly (Row | undefined)[]) =>
  rows.length > 1 && rows.every((row) => row?.kind !== "section");

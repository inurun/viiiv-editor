import { createListeners } from "@viiiv/ui-tree";
import { useSyncExternalStore } from "react";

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

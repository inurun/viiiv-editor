import { createListeners } from "@viiiv/ui-tree";

export function createSelection(initial: number | null = null) {
  let selected = initial;
  const rowListeners = createListeners<number>();
  const listeners = createListeners<null>();

  return {
    get: () => selected,
    select(id: number | null) {
      if (id === selected) return;
      const previous = selected;
      selected = id;
      if (previous !== null) rowListeners.notify(previous);
      if (id !== null) rowListeners.notify(id);
      listeners.notify(null);
    },
    subscribe: (listener: () => void) => listeners.subscribe(null, listener),
    subscribeRow: rowListeners.subscribe,
  };
}

export type Selection = ReturnType<typeof createSelection>;

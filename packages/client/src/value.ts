import { createListeners } from "@viiiv/ui-tree";

import { isSame } from "./same.ts";

// Setting an equal value keeps the old reference and notifies nobody.
export function createValue<T>(initial: T) {
  let value = initial;
  const listeners = createListeners<null>();

  return {
    get: () => value,
    set(next: T) {
      if (isSame(value, next)) return;
      value = next;
      listeners.notify(null);
    },
    subscribe: (listener: () => void) => listeners.subscribe(null, listener),
  };
}

export type Value<T> = ReturnType<typeof createValue<T>>;

import { createValue, type Value } from "@viiiv/client";

import { coalesce } from "./coalesce";

export type Live<T> = Value<T | null> & { refresh: () => Promise<void> };

// What the Host says now. It is null until the first answer, and nothing is asked before somebody looks.
export function live<T>(
  load: () => Promise<T>,
  watch: (changed: () => void) => Promise<void>,
): Live<T> {
  const value = createValue<T | null>(null);
  const refresh = coalesce(async () => value.set(await load()));
  // The next change asks again.
  const follow = () => void refresh().catch(() => {});
  let isWatched = false;
  return {
    ...value,
    refresh,
    subscribe(listener) {
      if (!isWatched) {
        isWatched = true;
        watch(follow).then(follow, () => {});
      }
      return value.subscribe(listener);
    },
  };
}

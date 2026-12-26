import type { Slots } from "@viiiv/ui-tree";
import { useCallback, useSyncExternalStore } from "react";

export function useSlot(slots: Slots, key: string) {
  const subscribe = useCallback(
    (listener: () => void) => slots.subscribe(key, listener),
    [slots, key],
  );
  return useSyncExternalStore(subscribe, () => slots.get(key));
}

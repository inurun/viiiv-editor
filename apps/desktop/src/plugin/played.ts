import type { Selection } from "@viiiv/client";
import { createContext, useCallback, useSyncExternalStore } from "react";

import type { Playback } from "../script/playback";

// What the Timeline shows of the playback. Null where there is none.
export const Played = createContext<{ playback: Playback; lengthMs: number } | null>(null);

// Whether this row is the one that is heard now.
export function useIsHeard(current: Selection, row: number) {
  const subscribe = useCallback(
    (listener: () => void) => current.subscribeRow(row, listener),
    [current, row],
  );
  return useSyncExternalStore(subscribe, () => current.get() === row);
}

import { createValue, isForOwners, useValue, type Store, type Surface } from "@viiiv/client";
import { useWords } from "@viiiv/i18n";
import { createContext, use, useMemo } from "react";

import type { StoreAccess } from "./StoreView";

// Missing while there is only a mock.
export const HostContext = createContext<StoreAccess | undefined>(undefined);

const NO_STORE = createValue<Store | null>(null);

// Null for a guest, who is not told.
export const useStore = () => useValue(use(HostContext)?.store ?? NO_STORE);

// Whether a place for a surface is worth showing. A guest is not told, so every place is there.
export function useIsDeclared() {
  const store = useStore();
  return (surface: Surface) =>
    store
      ? store.plugins.some(({ isEnabled, surfaces }) => isEnabled && surfaces.includes(surface))
      : !isForOwners(surface);
}

export function usePluginNames(): (plugin: string) => string {
  const t = useWords();
  const store = useStore();
  return (plugin) => t.say(store?.plugins.find(({ id }) => id === plugin)?.name ?? plugin);
}

export type Speakers = readonly string[] | undefined;

// The enabled plugins that say who speaks. The others at the picker only have voices.
export function useSpeakers(): Speakers {
  const store = useStore();
  return useMemo(
    () =>
      store?.plugins.flatMap(({ id, isEnabled, surfaces }) =>
        isEnabled && surfaces.includes("speaker-picker") && surfaces.includes("line-form")
          ? [id]
          : [],
      ),
    [store],
  );
}

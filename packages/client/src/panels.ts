import type { Text } from "@viiiv/i18n";
import { createListeners } from "@viiiv/ui-tree";

import { isEmptyView, isSameView, type Panel, type Surface, type SurfaceView } from "./panel.ts";
import { isSame } from "./same.ts";
import type { Selection } from "./selection.ts";

// Where a screen shows a surface. Without `row` it follows the selection, and null means the Script.
export type Place = { surface: Surface; row?: number | null };

type Entry = {
  place: Place;
  watchers: number;
  // The last one that arrived. It stays until the next one is there.
  panel: Panel<Text> | null;
  // The version at which the panel was still the same.
  ver: number;
  asked: SurfaceView | null;
};

const keyOf = ({ surface, row }: Place) => (row === undefined ? surface : `${surface}:${row}`);

// Holds the panels that somebody looks at, and no others. `changed` hears when these are not the same anymore.
export function createPanels(selection: Selection, changed: () => void) {
  const entries = new Map<string, Entry>();
  const listeners = createListeners<string>();
  let isWaiting = false;

  const viewOf = ({ surface, row }: Place): SurfaceView => ({
    surface,
    row: row === undefined ? selection.get() : row,
  });

  function set(key: string, entry: Entry, panel: Panel<Text> | null) {
    entry.ver = panel?.ver ?? 0;
    const { ver: _old, ...old } = entry.panel ?? {};
    const { ver: _new, ...next } = panel ?? {};
    if (isSame(old, next)) return;
    entry.panel = panel;
    listeners.notify(key);
  }

  // Waits for the end of the render, in which one place may go and come back.
  function settle() {
    if (isWaiting) return;
    isWaiting = true;
    queueMicrotask(() => {
      isWaiting = false;
      for (const [key, { watchers }] of entries) if (watchers === 0) entries.delete(key);
      changed();
    });
  }

  function wanted() {
    const views: SurfaceView[] = [];
    for (const [key, entry] of entries) {
      const view = viewOf(entry.place);
      if (isEmptyView(view)) set(key, entry, null);
      else views.push(view);
    }
    return views;
  }

  const seen = (isIt: (panel: Panel<Text>) => boolean) => {
    const found = [...entries.values()].filter(({ panel }) => panel !== null && isIt(panel));
    return found.length > 0 ? Math.max(...found.map(({ ver }) => ver)) : undefined;
  };

  return {
    get: (place: Place) => entries.get(keyOf(place))?.panel ?? null,
    subscribe(place: Place, listener: () => void) {
      const key = keyOf(place);
      const entry = entries.get(key) ?? { place, watchers: 0, panel: null, ver: 0, asked: null };
      entries.set(key, entry);
      if (entry.watchers++ === 0) settle();
      const unsubscribe = listeners.subscribe(key, listener);
      return () => {
        unsubscribe();
        if (--entry.watchers === 0) settle();
      };
    },
    // What the screen needs now.
    wanted,
    // The same for one surface, but only what was not taken since it was wanted first or since `forget`.
    take(surface: Surface) {
      wanted();
      const views: SurfaceView[] = [];
      for (const entry of entries.values()) {
        const view = viewOf(entry.place);
        if (view.surface !== surface || isEmptyView(view)) continue;
        if (entry.asked && isSameView(entry.asked, view)) continue;
        entry.asked = view;
        if (!views.some((other) => isSameView(other, view))) views.push(view);
      }
      return views;
    },
    forget(isStale: (view: SurfaceView) => boolean = () => true) {
      for (const entry of entries.values()) {
        if (entry.asked && isStale(entry.asked)) entry.asked = null;
      }
    },
    receive(view: SurfaceView, panel: Panel<Text> | null) {
      for (const [key, entry] of entries) {
        if (isSameView(viewOf(entry.place), view)) set(key, entry, panel);
      }
    },
    // Everything on the screen was still the same at `ver`.
    confirm(ver: number) {
      for (const entry of entries.values()) {
        const { panel, place } = entry;
        if (panel && isSameView(panel.view, viewOf(place))) entry.ver = Math.max(entry.ver, ver);
      }
    },
    // The version that the person saw, if there is a panel of it.
    seen: (view: SurfaceView) => seen((panel) => isSameView(panel.view, view)),
    seenRow: (row: number) => seen((panel) => panel.row?.id === row),
  };
}

export type Panels = ReturnType<typeof createPanels>;

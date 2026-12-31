import { useWords, type Text } from "@viiiv/i18n";
import { createSlots, type UiNode } from "@viiiv/ui-tree";
import { createContext, useMemo, useSyncExternalStore } from "react";

import { mergeTrees } from "./merge.ts";
import { isEmptyView, panelIn, pluginSlot, scoped, type Panel, type Surface } from "./panel.ts";
import type { Panels } from "./panels.ts";
import type { Workspace } from "./workspace.ts";

// The Host makes one panel for each row, so only the first rows are compared.
export const MAX_COMPARED = 50;

// The slots of a tree that stands for several rows which do not agree, with the options that some of them have.
export const MixedSlots = createContext<ReadonlyMap<string, readonly string[]>>(new Map());

function usePanels(panels: Panels, surface: Surface, rows: readonly number[]) {
  const [subscribe, get] = useMemo(() => {
    const places = rows.slice(0, MAX_COMPARED).map((row) => ({ surface, row }));
    let last: readonly (Panel<Text> | null)[] = [];
    return [
      (listener: () => void) => {
        const stops = places.map((place) => panels.subscribe(place, listener));
        return () => stops.forEach((stop) => stop());
      },
      () => {
        const next = places.map(panels.get);
        const isSame = next.length === last.length && next.every((panel, at) => panel === last[at]);
        if (!isSame) last = next;
        return last;
      },
    ] as const;
  }, [panels, surface, rows]);
  return useSyncExternalStore(subscribe, get);
}

type Merged = {
  plugin: string;
  nodes: readonly UiNode[];
  mixed: ReadonlyMap<string, readonly string[]>;
};

// What the plugins show about several rows at once. `only` and `except` are about the plugins.
export function useMerged({
  workspace,
  surface,
  rows,
  only,
  except,
}: {
  workspace: Workspace;
  surface: Surface;
  rows: readonly number[];
  only?: readonly string[];
  except?: readonly string[];
}) {
  const t = useWords();
  const panels = usePanels(workspace.panels, surface, rows).flatMap((panel) =>
    panel !== null && !isEmptyView(panel.view) && panel.row?.kind !== "section"
      ? [panelIn(t, panel)]
      : [],
  );
  const plugins = [...new Set(panels.flatMap((panel) => panel.plugins.map((it) => it.plugin)))];
  const merged = plugins.flatMap((plugin): Merged[] => {
    if (!(only?.includes(plugin) ?? true) || except?.includes(plugin)) return [];
    const trees = panels.map((panel) => panel.plugins.find((it) => it.plugin === plugin)?.tree);
    const found = mergeTrees(trees.map((tree) => tree ?? []));
    if (!found) return [];
    const view = { surface, row: null };
    const mixed = [...found.mixed].map(
      ([slot, used]) => [pluginSlot(view, plugin, slot), used] as const,
    );
    return [{ plugin, nodes: scoped(view, plugin, found.nodes), mixed: new Map(mixed) }];
  });
  return { merged, isLoaded: panels.length > 0 };
}

// A change goes to all of the rows, and one undo takes it back.
export function createManySlots(
  workspace: Workspace,
  surface: Surface,
  plugin: string,
  rows: readonly number[],
) {
  const prefix = pluginSlot({ surface, row: null }, plugin, "");
  return createSlots(async (key, value) => {
    const at = { surface, plugin, slot: key.slice(prefix.length) };
    // A section has none of these slots.
    const lines = rows.filter((id) => workspace.rows.get(id)?.kind !== "section");
    if (!(await workspace.setSlots(at, lines, value))) throw workspace.error.get();
  });
}

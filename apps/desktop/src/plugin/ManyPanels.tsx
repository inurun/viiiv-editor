import {
  isEmptyView,
  panelIn,
  pluginSlot,
  scoped,
  type Panel,
  type Panels,
  type Surface,
  type Workspace,
} from "@viiiv/client";
import { useWords, type Text } from "@viiiv/i18n";
import { buildTree, createSlots } from "@viiiv/ui-tree";
import { useMemo, useSyncExternalStore } from "react";

import { EmptyState } from "../ui/Notice";
import { mergeTrees } from "./merge";
import { Folds, usePluginNames } from "./PluginPanels";
import { MixedSlots, TreeView } from "./TreeView";

// The Host makes one panel for each row, so only the first rows are compared.
export const MAX_COMPARED = 50;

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

// What the plugins show about several rows at once. A change goes to all of them, and one undo takes it back.
export function ManyPanels({
  workspace,
  surface,
  rows,
  only,
  except,
  isOnline,
  shape,
}: {
  workspace: Workspace;
  surface: Surface;
  rows: readonly number[];
  only?: readonly string[];
  except?: readonly string[];
  isOnline: boolean;
  shape: "inline" | "accordion";
}) {
  const t = useWords();
  const names = usePluginNames();
  const panels = usePanels(workspace.panels, surface, rows).flatMap((panel) =>
    panel !== null && !isEmptyView(panel.view) && panel.row?.kind !== "section"
      ? [panelIn(t, panel)]
      : [],
  );
  const plugins = [...new Set(panels.flatMap((panel) => panel.plugins.map((it) => it.plugin)))];
  const shown = plugins.flatMap((plugin) => {
    if (!(only?.includes(plugin) ?? true) || except?.includes(plugin)) return [];
    const trees = panels.map((panel) => panel.plugins.find((it) => it.plugin === plugin)?.tree);
    const merged = mergeTrees(trees.map((tree) => tree ?? []));
    return merged ? [{ plugin, ...merged }] : [];
  });
  const bodies = shown.map(({ plugin, nodes, mixed }) => ({
    id: plugin,
    title: names.get(plugin) ?? plugin,
    body: (
      <ManyBody
        key={plugin}
        mixed={mixed}
        nodes={nodes}
        plugin={plugin}
        rows={rows}
        surface={surface}
        workspace={workspace}
      />
    ),
  }));
  return (
    <div
      aria-label={t.surfaces[surface]}
      className={`panels ${shape}`}
      inert={!isOnline}
      role="group"
    >
      {shape === "inline" ? bodies.map(({ body }) => body) : <Folds folds={bodies} />}
      {shape === "accordion" && panels.length > 0 && bodies.length === 0 && (
        <EmptyState title={t.plugin.nothingForAll} />
      )}
      {shape === "accordion" && rows.length > MAX_COMPARED && (
        <p className="note compared">{t.plugin.compared(MAX_COMPARED, rows.length)}</p>
      )}
    </div>
  );
}

function ManyBody({
  workspace,
  surface,
  plugin,
  rows,
  nodes,
  mixed,
}: {
  workspace: Workspace;
  surface: Surface;
  plugin: string;
  rows: readonly number[];
} & NonNullable<ReturnType<typeof mergeTrees>>) {
  const view = { surface, row: null };
  const slots = useMemo(() => {
    const prefix = pluginSlot({ surface, row: null }, plugin, "");
    return createSlots(async (key, value) => {
      const at = { surface, plugin, slot: key.slice(prefix.length) };
      // A section has none of these slots.
      const lines = rows.filter((id) => workspace.rows.get(id)?.kind !== "section");
      if (!(await workspace.setSlots(at, lines, value))) throw workspace.error.get();
    });
  }, [workspace, surface, plugin, rows]);
  return (
    <div className="plugin">
      <MixedSlots
        value={new Map([...mixed].map(([slot, used]) => [pluginSlot(view, plugin, slot), used]))}
      >
        <TreeView
          act={() => {}}
          play={() => {}}
          slots={slots}
          tree={buildTree(scoped(view, plugin, nodes))}
        />
      </MixedSlots>
    </div>
  );
}

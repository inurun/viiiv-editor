import {
  createManySlots,
  MAX_COMPARED,
  MixedSlots,
  useMerged,
  type Surface,
  type Workspace,
} from "@viiiv/client";
import { useWords } from "@viiiv/i18n";
import { buildTree } from "@viiiv/ui-tree";
import { useMemo } from "react";

import { EmptyState } from "../ui/Notice";
import { Folds, usePluginNames } from "./PluginPanels";
import { TreeView } from "./TreeView";

type Merged = ReturnType<typeof useMerged>["merged"][number];

// What the plugins show about several rows at once. A change goes to all of them, and one undo takes it back.
export function ManyPanels({
  isOnline,
  shape,
  ...about
}: Parameters<typeof useMerged>[0] & { isOnline: boolean; shape: "inline" | "accordion" }) {
  const t = useWords();
  const names = usePluginNames();
  const { workspace, surface, rows } = about;
  const { merged, isLoaded } = useMerged(about);
  const bodies = merged.map((shown) => ({
    id: shown.plugin,
    title: names.get(shown.plugin) ?? shown.plugin,
    body: (
      <ManyBody
        key={shown.plugin}
        rows={rows}
        shown={shown}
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
      {shape === "accordion" && isLoaded && bodies.length === 0 && (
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
  rows,
  shown: { plugin, nodes, mixed },
}: {
  workspace: Workspace;
  surface: Surface;
  rows: readonly number[];
  shown: Merged;
}) {
  const slots = useMemo(
    () => createManySlots(workspace, surface, plugin, rows),
    [workspace, surface, plugin, rows],
  );
  return (
    <div className="plugin">
      <MixedSlots value={mixed}>
        <TreeView act={() => {}} play={() => {}} slots={slots} tree={buildTree(nodes)} />
      </MixedSlots>
    </div>
  );
}

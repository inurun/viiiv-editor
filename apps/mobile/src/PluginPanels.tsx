import {
  createManySlots,
  isBlank,
  isSameView,
  MAX_COMPARED,
  MixedSlots,
  scoped,
  useMerged,
  usePanel,
  useSelected,
  type PluginPanel,
  type Surface,
  type SurfaceView,
  type Workspace,
} from "@viiiv/client";
import { useWords } from "@viiiv/i18n";
import { buildTree } from "@viiiv/ui-tree";
import { use, useMemo, useState } from "react";
import { Button, StyleSheet, Text, View } from "react-native";

import { HostContext, usePluginNames, useStore } from "./host";
import { play } from "./player";
import { Approval } from "./StoreView";
import { TreeView } from "./TreeView";

type About = {
  workspace: Workspace;
  surface: Surface;
  // Without it the panels follow the selection.
  row?: number | null;
  only?: readonly string[] | undefined;
  except?: readonly string[] | undefined;
  isOnline: boolean;
  // `inline` leaves out the names and says nothing while there is nothing to show.
  shape?: "sections" | "inline";
};

export function PluginPanels({
  workspace,
  surface,
  row,
  only,
  except,
  isOnline,
  shape = "sections",
}: About) {
  const t = useWords();
  const panel = usePanel(workspace.panels, surface, row);
  const selected = useSelected(workspace.selection);
  const isInline = shape === "inline";
  if (!panel) return isInline ? null : <Text style={styles.note}>{t.loading}</Text>;
  const shown = panel.plugins.filter(
    (found) =>
      (only?.includes(found.plugin) ?? true) &&
      !except?.includes(found.plugin) &&
      !(surface === "inspector" && isBlank(found)),
  );
  const isStale = !isSameView(panel.view, { surface, row: row === undefined ? selected : row });
  const isUsable = isOnline && !isStale;
  return (
    <View
      pointerEvents={isUsable ? "auto" : "none"}
      style={[isInline ? styles.inline : styles.sections, !isUsable && styles.old]}
    >
      {shown.length === 0 && !isInline && <Text>{t.plugin.nothingHere}</Text>}
      {shown.map((plugin) => (
        <PluginBody
          isInline={isInline}
          key={`${surface}:${panel.row?.id}:${plugin.plugin}`}
          shown={plugin}
          view={panel.view}
          workspace={workspace}
        />
      ))}
    </View>
  );
}

export function PluginBody({
  view,
  shown,
  workspace,
  isInline = false,
}: {
  view: SurfaceView;
  shown: PluginPanel;
  workspace: Workspace;
  isInline?: boolean;
}) {
  const t = useWords();
  const { plugin, tree: nodes, error, isBusy, isStopped } = shown;
  const host = use(HostContext);
  const store = useStore();
  const installed = store?.plugins.find(({ id }) => id === plugin);
  const name = usePluginNames()(plugin);
  const [playError, setPlayError] = useState<unknown>(null);
  const tree = useMemo(
    () => nodes && buildTree(scoped(view, plugin, nodes)),
    [view, plugin, nodes],
  );
  const message = error ?? playError;

  return (
    <View accessibilityState={{ busy: isBusy }} style={styles.plugin}>
      {!isInline && (
        <Text style={styles.note}>
          {isBusy ? t.plugin.working(name) : isStopped ? t.aside(name, t.mobile.stopped) : name}
        </Text>
      )}
      {host && installed && <Approval manager={host.manager} plugin={installed} />}
      {host && store && isStopped && (
        <Button
          onPress={() => void host.manager.reload(plugin).catch(() => {})}
          title={t.plugin.reload}
        />
      )}
      {tree && (
        <TreeView
          act={(action) => workspace.act(view, plugin, action)}
          play={(artifact) => {
            setPlayError(null);
            play(() => workspace.artifact(plugin, artifact), artifact).catch(setPlayError);
          }}
          slots={workspace.slots}
          tree={tree}
        />
      )}
      {message !== null && (
        <Text accessibilityRole="alert" style={styles.error}>
          {t.why(message)}
        </Text>
      )}
    </View>
  );
}

// What the plugins show about several rows at once. A change goes to all of them, and one undo takes it back.
export function ManyPanels({
  isOnline,
  shape = "sections",
  ...about
}: Parameters<typeof useMerged>[0] & Pick<About, "isOnline" | "shape">) {
  const t = useWords();
  const names = usePluginNames();
  const { merged, isLoaded } = useMerged(about);
  const { workspace, surface, rows } = about;
  const isInline = shape === "inline";
  return (
    <View
      pointerEvents={isOnline ? "auto" : "none"}
      style={[isInline ? styles.inline : styles.sections, !isOnline && styles.old]}
    >
      {merged.map((shown) => (
        <View key={shown.plugin} style={styles.plugin}>
          {!isInline && <Text style={styles.note}>{names(shown.plugin)}</Text>}
          <ManyBody rows={rows} shown={shown} surface={surface} workspace={workspace} />
        </View>
      ))}
      {!isInline && isLoaded && merged.length === 0 && <Text>{t.plugin.nothingForAll}</Text>}
      {!isInline && rows.length > MAX_COMPARED && (
        <Text style={styles.note}>{t.plugin.compared(MAX_COMPARED, rows.length)}</Text>
      )}
    </View>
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
  shown: ReturnType<typeof useMerged>["merged"][number];
}) {
  const slots = useMemo(
    () => createManySlots(workspace, surface, plugin, rows),
    [workspace, surface, plugin, rows],
  );
  return (
    <MixedSlots value={mixed}>
      <TreeView act={() => {}} play={() => {}} slots={slots} tree={buildTree(nodes)} />
    </MixedSlots>
  );
}

const styles = StyleSheet.create({
  sections: { gap: 16 },
  inline: { flexShrink: 1, gap: 8 },
  old: { opacity: 0.5 },
  plugin: { gap: 4 },
  note: { fontSize: 12, color: "#666" },
  error: { color: "crimson" },
});

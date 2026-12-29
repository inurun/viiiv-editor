import {
  createValue,
  isForOwners,
  isSameView,
  scoped,
  SURFACES,
  usePanel,
  useSelected,
  useValue,
  type PluginPanel,
  type Store,
  type Surface,
  type SurfaceView,
  type Workspace,
} from "@viiiv/client";
import { buildTree } from "@viiiv/ui-tree";
import { useMemo, useState } from "react";
import { Button, Pressable, ScrollView, StyleSheet, Text, View } from "react-native";

import { play } from "./player";
import { Approval, type StoreAccess } from "./StoreView";
import { TreeView } from "./TreeView";

// The ones that this app has a place for so far.
const SHOWN: readonly Surface[] = [
  "inspector",
  "speaker-picker",
  "bottom-panel",
  "export-target",
  "settings-page",
  "plugin-page",
];

const NO_STORE = createValue<Store | null>(null);

export function PanelView({
  workspace,
  isOnline,
  host,
}: {
  workspace: Workspace;
  isOnline: boolean;
  host: StoreAccess | undefined;
}) {
  const [surface, setSurface] = useState<Surface>("inspector");
  const panel = usePanel(workspace.panels, surface);
  const selected = useSelected(workspace.selection);
  // A guest gets none.
  const isOwner = useValue(host?.store ?? NO_STORE) !== null;
  const surfaces = SHOWN.filter((name) => isOwner || !isForOwners(name));
  const isUsable = isOnline && panel && isSameView(panel.view, { surface, row: selected });
  return (
    <>
      <View style={styles.surfaces}>
        {surfaces.map((name) => (
          <Pressable
            accessibilityRole="tab"
            accessibilityState={{ selected: name === surface }}
            key={name}
            onPress={() => setSurface(name)}
            style={[styles.surface, name === surface && styles.chosen]}
          >
            <Text>{SURFACES[name]}</Text>
          </Pressable>
        ))}
      </View>
      {panel && (
        <ScrollView keyboardShouldPersistTaps="handled" style={styles.panel}>
          <View pointerEvents={isUsable ? "auto" : "none"} style={!isUsable && styles.old}>
            {panel.plugins.length === 0 && <Text>ここに表示する Plugin はありません</Text>}
            {panel.plugins.map((shown) => (
              <OnePlugin
                host={host}
                key={`${panel.view.surface}:${panel.row?.id}:${shown.plugin}`}
                shown={shown}
                view={panel.view}
                workspace={workspace}
              />
            ))}
          </View>
        </ScrollView>
      )}
    </>
  );
}

function OnePlugin({
  view,
  shown,
  workspace,
  host,
}: {
  view: SurfaceView;
  shown: PluginPanel;
  workspace: Workspace;
  host: StoreAccess | undefined;
}) {
  const { plugin, tree: nodes, error, isBusy, isStopped } = shown;
  const store = useValue(host?.store ?? NO_STORE);
  const installed = store?.plugins.find(({ id }) => id === plugin);
  const [playError, setPlayError] = useState("");
  const tree = useMemo(
    () => nodes && buildTree(scoped(view, plugin, nodes)),
    [view, plugin, nodes],
  );
  const message = error ?? playError;

  return (
    <View accessibilityState={{ busy: isBusy }} style={styles.plugin}>
      <Text style={styles.name}>
        {plugin}
        {isBusy && "（処理中）"}
        {isStopped && "（停止中）"}
      </Text>
      {host && installed && <Approval manager={host.manager} plugin={installed} />}
      {host && store && isStopped && (
        <Button
          onPress={() => void host.manager.reload(plugin).catch(() => {})}
          title="Plugin を読み込み直す"
        />
      )}
      {tree && (
        <TreeView
          act={(action) => workspace.act(view, plugin, action)}
          play={(artifact) => {
            setPlayError("");
            play(() => workspace.artifact(plugin, artifact), artifact).catch((reason) =>
              setPlayError(String(reason)),
            );
          }}
          slots={workspace.slots}
          tree={tree}
        />
      )}
      {message !== "" && (
        <Text accessibilityRole="alert" style={styles.error}>
          {message}
        </Text>
      )}
    </View>
  );
}

const styles = StyleSheet.create({
  surfaces: { flexDirection: "row", flexWrap: "wrap" },
  surface: { minHeight: 44, justifyContent: "center", paddingHorizontal: 12 },
  chosen: { backgroundColor: "#dde8f4" },
  panel: { flexGrow: 0 },
  old: { opacity: 0.5 },
  plugin: { gap: 4, paddingBottom: 8 },
  name: { fontSize: 12, color: "#666" },
  error: { color: "crimson" },
});

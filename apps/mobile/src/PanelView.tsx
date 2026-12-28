import {
  createValue,
  scoped,
  useSelected,
  useValue,
  type PluginPanel,
  type Store,
} from "@viiiv/client";
import type { Workspace } from "@viiiv/remote";
import { buildTree } from "@viiiv/ui-tree";
import { useMemo, useState } from "react";
import { Button, ScrollView, StyleSheet, Text, View } from "react-native";

import { play } from "./player";
import { Approval, type StoreAccess } from "./StoreView";
import { TreeView } from "./TreeView";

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
  const panel = useValue(workspace.panel);
  const selected = useSelected(workspace.selection);
  if (!panel) return null;
  const { row, plugins } = panel;
  const isUsable = isOnline && row.id === selected;
  return (
    <ScrollView keyboardShouldPersistTaps="handled" style={styles.panel}>
      <View pointerEvents={isUsable ? "auto" : "none"} style={!isUsable && styles.old}>
        {plugins.map((shown) => (
          <OnePlugin
            host={host}
            key={`${row.id}:${shown.plugin}`}
            row={row.id}
            shown={shown}
            workspace={workspace}
          />
        ))}
      </View>
    </ScrollView>
  );
}

function OnePlugin({
  row,
  shown,
  workspace,
  host,
}: {
  row: number;
  shown: PluginPanel;
  workspace: Workspace;
  host: StoreAccess | undefined;
}) {
  const { plugin, tree: nodes, error, isBusy, isStopped } = shown;
  const store = useValue(host?.store ?? NO_STORE);
  const installed = store?.plugins.find(({ id }) => id === plugin);
  const [playError, setPlayError] = useState("");
  const tree = useMemo(() => nodes && buildTree(scoped(row, plugin, nodes)), [row, plugin, nodes]);
  const message = error ?? playError;

  return (
    <View accessibilityState={{ busy: isBusy }} style={styles.plugin}>
      <Text style={styles.name}>
        {plugin}
        {isBusy && "（処理中）"}
        {isStopped && "（停止中）"}
      </Text>
      {host && installed && <Approval manager={host.manager} plugin={installed} />}
      {host && isStopped && (
        <Button
          onPress={() => void host.manager.reload(plugin).catch(() => {})}
          title="Plugin を読み込み直す"
        />
      )}
      {tree && (
        <TreeView
          act={(action) => workspace.act(row, plugin, action)}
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
  panel: { flexGrow: 0 },
  old: { opacity: 0.5 },
  plugin: { gap: 4, paddingBottom: 8 },
  name: { fontSize: 12, color: "#666" },
  error: { color: "crimson" },
});

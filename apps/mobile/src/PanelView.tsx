import {
  createValue,
  isForOwners,
  isSameView,
  scoped,
  usePanel,
  useSelected,
  useValue,
  type PluginPanel,
  type Store,
  type Surface,
  type SurfaceView,
  type Workspace,
} from "@viiiv/client";
import { useWords } from "@viiiv/i18n";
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
  const t = useWords();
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
            <Text>{t.surfaces[name]}</Text>
          </Pressable>
        ))}
      </View>
      {panel && (
        <ScrollView keyboardShouldPersistTaps="handled" style={styles.panel}>
          <View pointerEvents={isUsable ? "auto" : "none"} style={!isUsable && styles.old}>
            {panel.plugins.length === 0 && <Text>{t.plugin.nothingHere}</Text>}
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
  const t = useWords();
  const { plugin, tree: nodes, error, isBusy, isStopped } = shown;
  const store = useValue(host?.store ?? NO_STORE);
  const installed = store?.plugins.find(({ id }) => id === plugin);
  const name = t.say(installed?.name ?? plugin);
  const [playError, setPlayError] = useState<unknown>(null);
  const tree = useMemo(
    () => nodes && buildTree(scoped(view, plugin, nodes)),
    [view, plugin, nodes],
  );
  const message = error ?? playError;

  return (
    <View accessibilityState={{ busy: isBusy }} style={styles.plugin}>
      <Text style={styles.name}>
        {isBusy ? t.plugin.working(name) : isStopped ? t.aside(name, t.mobile.stopped) : name}
      </Text>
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

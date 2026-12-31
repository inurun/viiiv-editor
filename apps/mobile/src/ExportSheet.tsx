import { usePanel, useValue, type ExportView, type Workspace } from "@viiiv/client";
import { useWords } from "@viiiv/i18n";
import { useState } from "react";
import { Button, Pressable, ScrollView, StyleSheet, Text, View } from "react-native";

import { usePluginNames, useStore } from "./host";
import { PluginPanels } from "./PluginPanels";
import { Progress } from "./Progress";
import { Sheet } from "./Sheet";

const TARGET = { surface: "export-target", row: null } as const;

type Props = { workspace: Workspace; isOnline: boolean };

// Its name tells how far a running export is, also while the sheet is closed.
export function ExportButton({ workspace, isOnline }: Props) {
  const t = useWords();
  const [isOpen, setIsOpen] = useState(false);
  const last = useValue(workspace.exporting);
  const isRunning = last?.state === "running";
  return (
    <>
      <Button
        onPress={() => setIsOpen(true)}
        title={isRunning ? t.header.exporting(last.percent) : t.export}
      />
      <Sheet close={() => setIsOpen(false)} isOpen={isOpen} title={t.export}>
        <ExportView isOnline={isOnline} workspace={workspace} />
      </Sheet>
    </>
  );
}

// What the Script can become, and below it how.
function ExportView({ workspace, isOnline }: Props) {
  const t = useWords();
  const panel = usePanel(workspace.panels, TARGET.surface, TARGET.row);
  const names = usePluginNames();
  const store = useStore();
  const [chosen, setChosen] = useState<string | null>(null);
  const targets = panel?.plugins.map(({ plugin }) => plugin) ?? [];
  const shown = targets.find((id) => id === chosen) ?? targets[0];
  const last = panel?.plugins.find(({ plugin }) => plugin === shown)?.export;
  const about = (id: string) => store?.plugins.find((plugin) => plugin.id === id)?.description;
  return (
    <ScrollView
      automaticallyAdjustKeyboardInsets
      contentContainerStyle={styles.content}
      keyboardShouldPersistTaps="handled"
    >
      {!isOnline && <Text accessibilityRole="alert">{t.mobile.notConnected}</Text>}
      {!panel && <Text style={styles.note}>{t.loading}</Text>}
      {panel && targets.length === 0 && <Text>{t.exportPage.noPlugins}</Text>}
      {targets.map((id) => (
        <Pressable
          accessibilityRole="radio"
          accessibilityState={{ checked: id === shown }}
          key={id}
          onPress={() => setChosen(id)}
          style={[styles.target, id === shown && styles.chosen]}
        >
          <Text>{names(id)}</Text>
          {about(id) !== undefined && <Text style={styles.note}>{t.say(about(id)!)}</Text>}
        </Pressable>
      ))}
      {shown && (
        <>
          <Text accessibilityRole="header" style={styles.title}>
            {t.exportPage.options}
          </Text>
          <PluginPanels
            isOnline={isOnline}
            key={shown}
            only={[shown]}
            row={TARGET.row}
            surface={TARGET.surface}
            workspace={workspace}
          />
          {last && (
            <LastExport
              isOnline={isOnline}
              last={last}
              retry={(action) => workspace.act(TARGET, shown, action)}
            />
          )}
        </>
      )}
    </ScrollView>
  );
}

// How far the last export is, or how it ended. Why it failed is with what the plugin shows.
function LastExport({
  last: { file, state, done, total, percent, atMs, action },
  isOnline,
  retry,
}: {
  last: ExportView;
  isOnline: boolean;
  retry: (action: string) => void;
}) {
  const t = useWords();
  const status = {
    running: t.exportPage.running(percent),
    done: t.shell.exportFinished,
    failed: t.exportPage.stopped,
  };
  return (
    <View style={styles.last}>
      <Text accessibilityRole="header" style={styles.title}>
        {t.exportPage.last}
      </Text>
      <Text>{file}</Text>
      {atMs !== undefined && <Text style={styles.note}>{`${t.day(atMs)} ${t.clock(atMs)}`}</Text>}
      {state !== "done" && (
        <View style={styles.progress}>
          <Progress label={t.export} percent={percent} />
        </View>
      )}
      <Text accessibilityLiveRegion="polite" style={state === "failed" && styles.failed}>
        {status[state]}
      </Text>
      {state !== "done" && total > 0 && (
        <Text style={styles.note}>{t.exportPage.lines(done, total)}</Text>
      )}
      {state === "done" && <Text style={styles.note}>{t.mobile.exportedOnPc}</Text>}
      {state === "failed" && action !== undefined && (
        <Button disabled={!isOnline} onPress={() => retry(action)} title={t.retry} />
      )}
    </View>
  );
}

const styles = StyleSheet.create({
  content: { padding: 16, paddingBottom: 48, gap: 8 },
  target: { minHeight: 44, justifyContent: "center", paddingHorizontal: 12, paddingVertical: 4 },
  chosen: { backgroundColor: "#dde8f4" },
  title: { marginTop: 8, fontWeight: "bold" },
  last: { gap: 4 },
  progress: { flexDirection: "row" },
  note: { fontSize: 12, color: "#666", fontVariant: ["tabular-nums"] },
  failed: { color: "crimson" },
});

import { canMerge, describeRange, usePicks, useView } from "@viiiv/client";
import { useWords } from "@viiiv/i18n";
import { useState } from "react";
import { Button, ScrollView, StyleSheet, Text, View } from "react-native";

import { useAction } from "./action";
import { AddSpeakerButton } from "./AddSpeakers";
import type { Editing } from "./editing";
import type { Speakers } from "./host";
import { ManyPanels } from "./PluginPanels";
import { Sheet } from "./Sheet";

// What a person can do to all the rows that they have picked.
export function SelectionBar({
  editing: { workspace, picks, actions },
  speakers,
  isOnline,
}: {
  editing: Editing;
  speakers: Speakers;
  isOnline: boolean;
}) {
  const t = useWords();
  const picked = usePicks(picks);
  // The rows around may be loaded later than they were picked.
  useView(workspace.rows);
  const { run, isPending } = useAction();
  const [isInspecting, setIsInspecting] = useState(false);
  const rows = picked.map(workspace.rows.get);
  const hasSections = rows.some((row) => row?.kind === "section");
  const range = describeRange(rows);
  const isDisabled = !isOnline || isPending;
  const form = {
    workspace,
    isOnline,
    rows: picked,
    surface: "line-form",
    shape: "inline",
  } as const;
  return (
    <ScrollView
      accessibilityLabel={t.editor.selection}
      contentContainerStyle={styles.content}
      keyboardShouldPersistTaps="handled"
      style={styles.bar}
    >
      <View style={styles.wrap}>
        <Text style={styles.count}>
          {hasSections ? t.rows(picked.length) : t.lines(picked.length)}
        </Text>
        {range && <Text style={styles.note}>{range}</Text>}
        <View style={styles.end}>
          <Button onPress={actions.stopPicking} title={t.commands["editor.clearSelection"]} />
        </View>
      </View>
      {picked.length === 0 ? (
        <Text style={styles.note}>{t.mobile.pickHint}</Text>
      ) : (
        <>
          <View style={styles.wrap}>
            <Button onPress={() => void actions.copy(picked)} title={t.copy} />
            <Button
              disabled={isDisabled}
              onPress={() => run(() => actions.duplicate(picked))}
              title={t.commands["editor.duplicateLines"]}
            />
            <Button
              disabled={isDisabled || !canMerge(rows)}
              onPress={() => run(() => actions.merge(picked))}
              title={t.editor.merge}
            />
            <Button
              disabled={isDisabled}
              onPress={() => actions.startMoving(picked)}
              title={t.mobile.move}
            />
            <Button onPress={() => setIsInspecting(true)} title={t.surfaces.inspector} />
            <Button
              color="crimson"
              disabled={isDisabled}
              onPress={() => run(() => actions.remove(picked))}
              title={t.delete}
            />
          </View>
          {speakers && <ManyPanels {...form} only={speakers} />}
          <ManyPanels {...form} {...(speakers && { except: speakers })} />
          <View style={styles.wrap}>
            <AddSpeakerButton isOnline={isOnline} workspace={workspace} />
          </View>
        </>
      )}
      <Sheet
        close={() => setIsInspecting(false)}
        isOpen={isInspecting && picked.length > 0}
        title={t.aside(t.surfaces.inspector, t.lines(picked.length))}
      >
        <ScrollView
          automaticallyAdjustKeyboardInsets
          contentContainerStyle={styles.sheet}
          keyboardShouldPersistTaps="handled"
        >
          <ManyPanels isOnline={isOnline} rows={picked} surface="inspector" workspace={workspace} />
        </ScrollView>
      </Sheet>
    </ScrollView>
  );
}

const styles = StyleSheet.create({
  bar: { flexGrow: 0, maxHeight: "55%", borderTopWidth: 1, borderColor: "#ccc" },
  content: { padding: 8, gap: 8 },
  wrap: { flexDirection: "row", flexWrap: "wrap", alignItems: "center", gap: 4 },
  count: { fontWeight: "bold" },
  note: { fontSize: 12, color: "#666", fontVariant: ["tabular-nums"] },
  end: { marginLeft: "auto" },
  sheet: { padding: 16, paddingBottom: 48 },
});

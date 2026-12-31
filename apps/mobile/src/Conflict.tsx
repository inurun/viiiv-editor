import { retrySlot, textSlot, usePeople, useSlot, type Row, type Workspace } from "@viiiv/client";
import { useWords } from "@viiiv/i18n";
import { Button, StyleSheet, Text, View } from "react-native";

// Somebody else changed the text while this person did. The row holds theirs, and the slot mine.
export function Conflict({
  row,
  workspace: { slots, people },
  isOnline,
}: {
  row: Row;
  workspace: Workspace;
  isOnline: boolean;
}) {
  const t = useWords();
  const key = textSlot(row.id);
  const slot = useSlot(slots, key);
  const other = usePeople(people).find((person) => person.row === row.id);
  if (!slot) return null;
  return (
    <View accessibilityRole="alert" style={styles.conflict}>
      <Text style={styles.title}>{t.mobile.conflict}</Text>
      <Text style={styles.side}>{other?.name ?? t.editor.theirs}</Text>
      <Text style={styles.text}>{row.text || t.empty}</Text>
      <Text style={styles.side}>{t.mobile.mine}</Text>
      <Text style={styles.text}>{(slot.value as string) || t.empty}</Text>
      <View style={styles.buttons}>
        <Button
          disabled={!isOnline}
          onPress={() => slots.discard(key)}
          title={t.editor.useTheirs}
        />
        <Button
          disabled={!isOnline}
          onPress={() => retrySlot(slots, key)}
          title={t.editor.keepMine}
        />
      </View>
    </View>
  );
}

const styles = StyleSheet.create({
  conflict: { gap: 4, padding: 8, borderWidth: 1, borderColor: "#d9822b" },
  title: { fontWeight: "bold" },
  side: { fontSize: 12, color: "#666" },
  text: { padding: 4, backgroundColor: "#f6f6f6" },
  buttons: { flexDirection: "row", flexWrap: "wrap", justifyContent: "space-around" },
});

import { isInPlace, TOP, useRow, useSelected, useValue, useView } from "@viiiv/client";
import { useWords } from "@viiiv/i18n";
import { Button, StyleSheet, Text, View } from "react-native";

import { useAction } from "./action";
import type { Editing } from "./editing";

// Rows move in two steps, because a finger that scrolls drops them at a wrong place too easily.
export function MoveBar({ editing, isOnline }: { editing: Editing; isOnline: boolean }) {
  const t = useWords();
  const { workspace, moving, target, actions } = editing;
  const ids = useValue(moving);
  const after = useSelected(target);
  const row = useRow(workspace.rows, after);
  const view = useView(workspace.rows);
  const { run, isPending } = useAction();
  const isDisabled = !isOnline || isPending;
  const isUseless = (place: number) => isInPlace(view, new Set(ids), place);
  const move = (place: number | null) => () => run(() => actions.moveTo(place));
  return (
    <View style={styles.bar}>
      <Text style={styles.title}>{t.mobile.moving(ids.length)}</Text>
      <Text numberOfLines={1} style={styles.note}>
        {after === null ? t.mobile.moveHint : t.mobile.writesBelow(row?.text || t.empty)}
      </Text>
      <View style={styles.buttons}>
        <Button onPress={actions.stopMoving} title={t.cancel} />
        <Button disabled={isDisabled} onPress={move(TOP)} title={t.mobile.toStart} />
        <Button disabled={isDisabled} onPress={move(null)} title={t.mobile.toEnd} />
        <Button
          disabled={isDisabled || after === null || isUseless(after)}
          onPress={move(after)}
          title={t.mobile.moveHere}
        />
      </View>
    </View>
  );
}

const styles = StyleSheet.create({
  bar: { padding: 8, gap: 4, borderTopWidth: 1, borderColor: "#ccc" },
  title: { fontWeight: "bold" },
  note: { fontSize: 12, color: "#666" },
  buttons: { flexDirection: "row", flexWrap: "wrap", justifyContent: "space-between" },
});

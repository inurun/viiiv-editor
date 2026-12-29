import {
  ROLES,
  textSlot,
  usePeople,
  useRow,
  useSelected,
  useSlot,
  useValue,
  type Workspace,
} from "@viiiv/client";
import { Button, StyleSheet, Text, TextInput, View } from "react-native";

import { PanelView } from "./PanelView";
import { RowList } from "./RowList";
import type { StoreAccess } from "./StoreView";
import { tracer } from "./trace";
import { Rejection } from "./TreeView";

type Props = {
  workspace: Workspace;
  isOnline: boolean;
  // Missing while there is only a mock.
  host?: StoreAccess;
};

export function Editor({ workspace, isOnline, host }: Props) {
  const { selection, slots } = workspace;

  function select(id: number) {
    const previous = selection.get();
    if (previous !== id) tracer?.frame("select");
    if (previous !== null) void slots.commit(textSlot(previous));
    workspace.select(id);
  }

  return (
    <>
      <Toolbar isOnline={isOnline} workspace={workspace} />
      <RowList select={select} workspace={workspace} />
      <Selected host={host} isOnline={isOnline} workspace={workspace} />
    </>
  );
}

function Toolbar({ workspace, isOnline }: { workspace: Workspace; isOnline: boolean }) {
  const { insert, remove, undo, redo } = workspace;
  const selected = useSelected(workspace.selection);
  const waiting = useValue(workspace.waiting);
  const error = useValue(workspace.error);
  const people = usePeople(workspace.people);
  return (
    <View>
      <View style={styles.toolbar}>
        <Button
          disabled={!isOnline}
          onPress={() => void insert(selected, "line", [""])}
          title="行を追加"
        />
        <Button
          disabled={!isOnline || selected === null}
          onPress={() => selected !== null && void remove([selected])}
          title="削除"
        />
        <Button disabled={!isOnline} onPress={undo} title="元に戻す" />
        <Button disabled={!isOnline} onPress={redo} title="やり直す" />
        <Text accessibilityLabel={waiting > 0 ? "保存中" : "保存済み"}>
          {waiting > 0 ? "…" : "✓"}
        </Text>
      </View>
      {people.length > 0 && (
        <Text style={styles.people}>
          開いている人：
          {people.map(({ name, role }) => `${name}（${ROLES[role]}）`).join("、")}
        </Text>
      )}
      {error !== "" && (
        <Text accessibilityRole="alert" style={styles.error}>
          {error}
        </Text>
      )}
    </View>
  );
}

function Selected({ workspace, isOnline, host }: Props) {
  const { rows, slots } = workspace;
  const selected = useSelected(workspace.selection);
  const row = useRow(rows, selected);
  const key = textSlot(selected ?? 0);
  const slot = useSlot(slots, key);
  return (
    <View style={styles.selected}>
      {/* A reused input could deliver an unconfirmed IME composition to the next row. */}
      {row && (
        <TextInput
          accessibilityLabel="台詞"
          editable={isOnline}
          key={selected}
          onChangeText={(text) => slots.input(key, text)}
          onEndEditing={() => slots.commit(key)}
          style={styles.input}
          value={(slot?.value as string | undefined) ?? row.text}
        />
      )}
      <Rejection slotKey={key} slots={slots} />
      <PanelView host={host} isOnline={isOnline} workspace={workspace} />
    </View>
  );
}

const styles = StyleSheet.create({
  toolbar: { flexDirection: "row", alignItems: "center" },
  people: { paddingHorizontal: 8, fontSize: 12, color: "#666" },
  error: { color: "crimson", padding: 8 },
  selected: { maxHeight: "55%", padding: 8, gap: 8 },
  input: { borderWidth: 1, borderColor: "#ccc", padding: 8 },
});

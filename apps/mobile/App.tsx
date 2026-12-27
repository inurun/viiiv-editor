import { createSelection, useRow, useSelected, useSlot } from "@viiiv/client";
import { accentTree, buildTree } from "@viiiv/ui-tree";
import { KeyboardAvoidingView, StyleSheet, TextInput, View } from "react-native";

import { createMock, ROW_COUNT } from "./src/mock";
import { RowList } from "./src/RowList";
import { tracer } from "./src/trace";
import { Rejection, TreeView } from "./src/TreeView";

const mock = createMock();
const selection = createSelection(1);
const ids = Array.from({ length: ROW_COUNT }, (_, at) => at + 1);

function select(id: number) {
  const previous = selection.get();
  if (previous !== id) tracer?.frame("select");
  if (previous !== null) void mock.slots.commit(`text:${previous}`);
  selection.select(id);
}

export function App() {
  return (
    <KeyboardAvoidingView behavior="padding" style={styles.container}>
      <RowList ids={ids} rows={mock} select={select} selection={selection} slots={mock.slots} />
      <Panel />
    </KeyboardAvoidingView>
  );
}

function Panel() {
  const selected = useSelected(selection)!;
  const line = useRow(mock, selected)!;
  const textKey = `text:${selected}`;
  const textSlot = useSlot(mock.slots, textKey);
  const tree = buildTree(accentTree(line));

  function reset() {
    mock.slots.input(`pitch:${selected}`, null);
    mock.slots.input(`speed:${selected}`, null);
    void mock.slots.commit(`pitch:${selected}`);
    void mock.slots.commit(`speed:${selected}`);
  }

  return (
    <View style={styles.panel}>
      {/* A reused input could deliver an unconfirmed IME composition to the next row. */}
      <TextInput
        key={selected}
        onChangeText={(text) => mock.slots.input(textKey, text)}
        onEndEditing={() => mock.slots.commit(textKey)}
        style={styles.input}
        value={(textSlot?.value as string | undefined) ?? line.text}
      />
      <Rejection slots={mock.slots} slotKey={textKey} />
      <TreeView act={reset} slots={mock.slots} tree={tree} />
    </View>
  );
}

const styles = StyleSheet.create({
  container: { flex: 1, paddingTop: 48, backgroundColor: "#fff" },
  panel: { padding: 8, gap: 8 },
  input: { borderWidth: 1, borderColor: "#ccc", padding: 8 },
});

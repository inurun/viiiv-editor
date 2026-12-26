import { accentTree, buildTree } from "@viiiv/ui-tree";
import { useState, useSyncExternalStore } from "react";
import { KeyboardAvoidingView, StyleSheet, TextInput, View } from "react-native";

import { createMock, ROW_COUNT } from "./src/mock";
import { RowList } from "./src/RowList";
import { Rejection, TreeView } from "./src/TreeView";
import { useSlot } from "./src/useSlot";

const mock = createMock();
const ids = Array.from({ length: ROW_COUNT }, (_, at) => at + 1);

export function App() {
  const version = useSyncExternalStore(mock.subscribe, mock.version);
  const [selected, setSelected] = useState(1);
  const line = mock.line(selected);
  const textKey = `text:${selected}`;
  const textSlot = useSlot(mock.slots, textKey);
  const tree = buildTree(accentTree(line));

  function select(id: number) {
    void mock.slots.commit(textKey);
    setSelected(id);
  }

  function reset() {
    mock.slots.input(`pitch:${selected}`, null);
    mock.slots.input(`speed:${selected}`, null);
    void mock.slots.commit(`pitch:${selected}`);
    void mock.slots.commit(`speed:${selected}`);
  }

  return (
    <KeyboardAvoidingView behavior="padding" style={styles.container}>
      <RowList
        ids={ids}
        line={mock.line}
        select={select}
        selected={selected}
        slots={mock.slots}
        version={version}
      />
      <View style={styles.panel}>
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
    </KeyboardAvoidingView>
  );
}

const styles = StyleSheet.create({
  container: { flex: 1, paddingTop: 48, backgroundColor: "#fff" },
  panel: { padding: 8, gap: 8 },
  input: { borderWidth: 1, borderColor: "#ccc", padding: 8 },
});

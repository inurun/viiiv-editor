import { useSlot } from "@viiiv/client";
import { useWords } from "@viiiv/i18n";
import type { Slots, UiNode } from "@viiiv/ui-tree";
import { useState } from "react";
import {
  Button,
  FlatList,
  Modal,
  Pressable,
  StyleSheet,
  Text,
  TextInput,
  View,
} from "react-native";

const SEARCHED_FROM = 10;
const OPTION_HEIGHT = 44;

type Option = { value: string | null; label: string };

export function Select({
  node,
  none,
  slots,
}: {
  node: Extract<UiNode, { kind: "select" }>;
  // What it says while nothing is chosen.
  none: string;
  slots: Slots;
}) {
  const t = useWords();
  const slot = useSlot(slots, node.slot);
  const [isOpen, setIsOpen] = useState(false);
  const value = slot ? slot.value : node.value;
  const chosen = node.options.find((option) => option.value === value) ?? {
    label: none,
  };

  function choose(next: string | null) {
    setIsOpen(false);
    if (next === value) return;
    slots.input(node.slot, next);
    void slots.commit(node.slot);
  }

  return (
    <>
      <Pressable
        accessibilityHint={t.mobile.openOptions}
        accessibilityRole="button"
        onPress={() => setIsOpen(true)}
        style={styles.chosen}
      >
        <Text>{chosen.label} ▾</Text>
      </Pressable>
      <Modal
        animationType="slide"
        onRequestClose={() => setIsOpen(false)}
        presentationStyle="pageSheet"
        visible={isOpen}
      >
        <Options
          choose={choose}
          close={() => setIsOpen(false)}
          options={node.options}
          value={value}
        />
      </Modal>
    </>
  );
}

function Options({
  options,
  value,
  choose,
  close,
}: {
  options: readonly Option[];
  value: unknown;
  choose: (value: string | null) => void;
  close: () => void;
}) {
  const t = useWords();
  const [query, setQuery] = useState("");
  const wanted = query.trim().toLowerCase();
  const found = options.filter(({ label }) => label.toLowerCase().includes(wanted));
  return (
    <View style={styles.options}>
      <Button onPress={close} title={t.close} />
      {options.length >= SEARCHED_FROM && (
        <TextInput
          accessibilityLabel={t.mobile.searchOptions}
          autoCorrect={false}
          onChangeText={setQuery}
          placeholder={t.search}
          style={styles.search}
          value={query}
        />
      )}
      <FlatList
        data={wanted === "" ? [{ value: null, label: t.none }, ...found] : found}
        getItemLayout={(_, index) => ({
          length: OPTION_HEIGHT,
          offset: OPTION_HEIGHT * index,
          index,
        })}
        keyExtractor={(option) => option.value ?? ""}
        keyboardShouldPersistTaps="handled"
        renderItem={({ item }) => (
          <Pressable
            accessibilityRole="radio"
            accessibilityState={{ checked: item.value === value }}
            onPress={() => choose(item.value)}
            style={[styles.option, item.value === value && styles.checked]}
          >
            <Text numberOfLines={1}>{item.label}</Text>
          </Pressable>
        )}
      />
    </View>
  );
}

const styles = StyleSheet.create({
  chosen: {
    minHeight: 44,
    justifyContent: "center",
    paddingHorizontal: 12,
    backgroundColor: "#eee",
  },
  options: { flex: 1, padding: 16, gap: 8 },
  search: { borderWidth: 1, borderColor: "#ccc", padding: 8 },
  option: { height: OPTION_HEIGHT, justifyContent: "center", paddingHorizontal: 12 },
  checked: { backgroundColor: "#dde8f4" },
});

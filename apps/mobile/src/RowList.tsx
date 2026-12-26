import type { AccentLine, Slots } from "@viiiv/ui-tree";
import { memo } from "react";
import { FlatList, Pressable, StyleSheet, Text } from "react-native";

import { useSlot } from "./useSlot";

const ROW_HEIGHT = 44;

export function RowList({
  ids,
  line,
  slots,
  selected,
  select,
  version,
}: {
  ids: readonly number[];
  line: (id: number) => AccentLine;
  slots: Slots;
  selected: number;
  select: (id: number) => void;
  version: number;
}) {
  return (
    <FlatList
      data={ids}
      extraData={`${selected}:${version}`}
      getItemLayout={(_, index) => ({ length: ROW_HEIGHT, offset: ROW_HEIGHT * index, index })}
      keyExtractor={String}
      renderItem={({ item }) => (
        <Line
          id={item}
          isSelected={item === selected}
          select={select}
          slots={slots}
          text={line(item).text}
        />
      )}
      style={styles.list}
    />
  );
}

const Line = memo(function Line({
  id,
  text,
  slots,
  isSelected,
  select,
}: {
  id: number;
  text: string;
  slots: Slots;
  isSelected: boolean;
  select: (id: number) => void;
}) {
  const slot = useSlot(slots, `text:${id}`);
  return (
    <Pressable onPress={() => select(id)} style={[styles.row, isSelected && styles.selected]}>
      <Text numberOfLines={1} style={slot?.state === "rejected" && styles.rejected}>
        {id} {(slot?.value as string | undefined) ?? text}
      </Text>
    </Pressable>
  );
});

const styles = StyleSheet.create({
  list: { flex: 1 },
  row: { height: ROW_HEIGHT, justifyContent: "center", paddingHorizontal: 8 },
  selected: { backgroundColor: "#dde8f4" },
  rejected: { color: "crimson" },
});

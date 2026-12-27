import { useIsSelected, useRow, useSlot, type RowSource, type Selection } from "@viiiv/client";
import type { AccentLine, Slots } from "@viiiv/ui-tree";
import { memo } from "react";
import { FlatList, Pressable, StyleSheet, Text } from "react-native";

const ROW_HEIGHT = 44;

export function RowList({
  ids,
  rows,
  slots,
  selection,
  select,
}: {
  ids: readonly number[];
  rows: RowSource<AccentLine>;
  slots: Slots;
  selection: Selection;
  select: (id: number) => void;
}) {
  return (
    <FlatList
      data={ids}
      getItemLayout={(_, index) => ({ length: ROW_HEIGHT, offset: ROW_HEIGHT * index, index })}
      keyExtractor={String}
      renderItem={({ item }) => (
        <Line id={item} rows={rows} select={select} selection={selection} slots={slots} />
      )}
      style={styles.list}
    />
  );
}

const Line = memo(function Line({
  id,
  rows,
  slots,
  selection,
  select,
}: {
  id: number;
  rows: RowSource<AccentLine>;
  slots: Slots;
  selection: Selection;
  select: (id: number) => void;
}) {
  const line = useRow(rows, id);
  const slot = useSlot(slots, `text:${id}`);
  const isSelected = useIsSelected(selection, id);
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityState={{ selected: isSelected }}
      onPress={() => select(id)}
      style={[styles.row, isSelected && styles.selected]}
    >
      <Text numberOfLines={1} style={slot?.state === "rejected" && styles.rejected}>
        {id} {(slot?.value as string | undefined) ?? line?.text}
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

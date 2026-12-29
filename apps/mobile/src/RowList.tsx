import {
  describeTime,
  textSlot,
  useIsSelected,
  useRow,
  useSlot,
  useView,
  type People,
  type Row,
  type RowSource,
  type Selection,
  type View,
  type Workspace,
} from "@viiiv/client";
import { rangeAround, visibleRange, type Slots } from "@viiiv/ui-tree";
import { memo } from "react";
import {
  Pressable,
  StyleSheet,
  Text,
  View as Box,
  VirtualizedList,
  type NativeScrollEvent,
  type NativeSyntheticEvent,
} from "react-native";

const ROW_HEIGHT = 44;
const LOADED = { buffer: 150, margin: 80 };

type Item = { id: number | null };

const itemAt = ({ start, ids }: View, index: number): Item => ({ id: ids[index - start] ?? null });

export function RowList({
  workspace,
  select,
}: {
  workspace: Workspace;
  select: (id: number) => void;
}) {
  const { rows, slots, selection, people } = workspace;
  const view = useView(rows);

  function follow({ nativeEvent }: NativeSyntheticEvent<NativeScrollEvent>) {
    const { contentOffset, layoutMeasurement } = nativeEvent;
    const visible = visibleRange(contentOffset.y, layoutMeasurement.height, ROW_HEIGHT, view.total);
    const next = rangeAround(visible, workspace.range(), view.total, LOADED);
    if (next) workspace.show(next.start, next.count);
  }

  return (
    <VirtualizedList
      data={view}
      getItem={itemAt}
      getItemCount={({ total }: View) => total}
      getItemLayout={(_, index) => ({ length: ROW_HEIGHT, offset: ROW_HEIGHT * index, index })}
      // A row that has not arrived has no ID yet.
      keyExtractor={({ id }: Item, index) => (id === null ? `at ${index}` : `${id}`)}
      onScroll={follow}
      renderItem={({ item: { id } }: { item: Item }) =>
        id === null ? (
          <Box style={styles.row}>
            <Text>…</Text>
          </Box>
        ) : (
          <Line
            id={id}
            people={people}
            rows={rows}
            select={select}
            selection={selection}
            slots={slots}
          />
        )
      }
      scrollEventThrottle={50}
      style={styles.list}
    />
  );
}

const Line = memo(function Line({
  id,
  rows,
  slots,
  selection,
  people,
  select,
}: {
  id: number;
  rows: RowSource<Row>;
  slots: Slots;
  selection: Selection;
  people: People;
  select: (id: number) => void;
}) {
  const row = useRow(rows, id);
  const others = useRow(people, id);
  const slot = useSlot(slots, textSlot(id));
  const isSelected = useIsSelected(selection, id);
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityState={{ selected: isSelected }}
      onPress={() => select(id)}
      style={[styles.row, isSelected && styles.selected]}
    >
      <Text
        numberOfLines={1}
        style={[
          row?.kind === "section" && styles.section,
          slot?.state === "rejected" && styles.rejected,
          styles.text,
        ]}
      >
        {id} {(slot?.value as string | undefined) ?? row?.text}
      </Text>
      {row?.time && <Text style={styles.time}>{describeTime(row.time)}</Text>}
      {others?.map((person) => (
        <Text key={person.id} numberOfLines={1} style={styles.person}>
          {person.name}
        </Text>
      ))}
    </Pressable>
  );
});

const styles = StyleSheet.create({
  list: { flex: 1 },
  row: {
    height: ROW_HEIGHT,
    flexDirection: "row",
    alignItems: "center",
    gap: 8,
    paddingHorizontal: 8,
  },
  text: { flex: 1 },
  time: { fontSize: 12, color: "#666", fontVariant: ["tabular-nums"] },
  person: { maxWidth: 120, paddingHorizontal: 6, fontSize: 12, backgroundColor: "#ffe0b0" },
  selected: { backgroundColor: "#dde8f4" },
  section: { fontWeight: "bold" },
  rejected: { color: "crimson" },
});

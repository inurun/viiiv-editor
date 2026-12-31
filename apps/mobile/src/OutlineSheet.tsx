import { outlineAround, useSelected, useView, type Jump } from "@viiiv/client";
import { useWords } from "@viiiv/i18n";
import { useState } from "react";
import { Button, FlatList, Pressable, StyleSheet, Text } from "react-native";

import { Failure, useAnswer } from "./action";
import type { Editing } from "./editing";
import { Sheet } from "./Sheet";

// How many rows it lists above the first visible one, and in all.
const NEARBY = { above: 4, count: 30 };

type Props = { editing: Editing; isOnline: boolean };

export function OutlineButton(props: Props) {
  const t = useWords();
  const [isOpen, setIsOpen] = useState(false);
  const close = () => setIsOpen(false);
  return (
    <>
      <Button onPress={() => setIsOpen(true)} title={t.editor.outline} />
      <Sheet close={close} isOpen={isOpen} title={t.editor.outline}>
        <Outline
          {...props}
          jump={(match) => {
            close();
            props.editing.jump(match);
          }}
        />
      </Sheet>
    </>
  );
}

// The rows around and all sections, each of which leads to its place.
function Outline({ editing: { workspace, top }, isOnline, jump }: Props & { jump: Jump }) {
  const t = useWords();
  const { rows, selection, outline } = workspace;
  const { start } = useView(rows);
  const selected = useSelected(selection);
  const { answer, error } = useAnswer(outline, `${isOnline}`);
  const first = Math.max(0, top() - start - NEARBY.above);
  const { above, below, entries } = outlineAround(rows, answer ?? [], {
    first,
    count: NEARBY.count,
  });
  return (
    <FlatList
      data={entries}
      keyExtractor={({ id }) => `${id}`}
      ListFooterComponent={
        <>
          {below > 0 && <Text style={styles.note}>{t.editor.below(below)}</Text>}
          <Failure error={error} />
        </>
      }
      ListHeaderComponent={
        above > 0 ? <Text style={styles.note}>{t.editor.above(above)}</Text> : undefined
      }
      renderItem={({ item: { isSection, ...match } }) => (
        <Pressable
          accessibilityRole="button"
          accessibilityState={{ selected: match.id === selected }}
          onPress={() => jump(match)}
          style={[styles.entry, match.id === selected && styles.selected]}
        >
          <Text style={styles.note}>{t.count(match.index + 1)}</Text>
          <Text numberOfLines={1} style={[styles.text, isSection && styles.section]}>
            {match.text || t.empty}
          </Text>
        </Pressable>
      )}
    />
  );
}

const styles = StyleSheet.create({
  entry: {
    minHeight: 44,
    flexDirection: "row",
    alignItems: "center",
    gap: 8,
    paddingHorizontal: 16,
  },
  selected: { backgroundColor: "#dde8f4" },
  text: { flex: 1 },
  section: { fontWeight: "bold" },
  note: { paddingHorizontal: 8, fontSize: 12, color: "#666", fontVariant: ["tabular-nums"] },
});

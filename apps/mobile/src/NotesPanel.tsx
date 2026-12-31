import {
  describeCheck,
  shortenStart,
  useNotesList,
  useValue,
  type Jump,
  type ListedNote,
  type NoteKind,
  type NotesList,
  type Workspace,
} from "@viiiv/client";
import { englishOf, useWords } from "@viiiv/i18n";
import { visibleRange } from "@viiiv/ui-tree";
import { memo, useEffect, useEffectEvent, useRef } from "react";
import {
  Button,
  Pressable,
  ScrollView,
  StyleSheet,
  Text,
  View,
  VirtualizedList,
  type NativeScrollEvent,
  type NativeSyntheticEvent,
} from "react-native";

import type { Editing } from "./editing";
import { useIsDeclared } from "./host";
import { NoteButtons, NoteText } from "./Notes";
import { PluginPanels } from "./PluginPanels";
import { Progress } from "./Progress";
import { Picker } from "./Select";

const NOTE_HEIGHT = 64;
// What stands before the part that a note is about must not push it out of sight.
const MAX_BEFORE = 12;

const shorten = (before: string) => shortenStart(before, MAX_BEFORE);

type Props = { kind: NoteKind; editing: Editing; isOnline: boolean };

type Item = ListedNote | null;

const itemAt = ({ start, notes }: NotesList, index: number): Item => notes[index - start] ?? null;

// Everything of one kind in the order of the Script. Only the part that is visible is loaded.
export function NotesPanel({ kind, editing: { workspace, jump }, isOnline }: Props) {
  const t = useWords();
  const { accept, dismiss } = workspace;
  const shown = useNotesList(workspace, kind);
  const { page, category, isPast, everything } = shown;
  const canCheck = useIsDeclared()("review-panel");
  const place = useRef({ top: 0, height: 0 });

  function follow() {
    if (!page) return;
    const { top, height } = place.current;
    const last = Math.max(0, page.total * NOTE_HEIGHT - height);
    shown.follow(visibleRange(Math.min(top, last), height, NOTE_HEIGHT, page.total));
  }

  const comeBack = useEffectEvent(follow);
  useEffect(() => {
    if (isPast) comeBack();
  }, [isPast]);

  return (
    <>
      <ScrollView
        contentContainerStyle={styles.tools}
        keyboardShouldPersistTaps="handled"
        style={styles.head}
      >
        {canCheck && (
          <PluginPanels
            isOnline={isOnline}
            row={null}
            shape="inline"
            surface="review-panel"
            workspace={workspace}
          />
        )}
        <Checks isOnline={isOnline} workspace={workspace} />
        {page && everything && page.total > 0 && (
          <View style={styles.actions}>
            {(page.categories.length > 1 || category !== null) && (
              <Picker
                choose={shown.setCategory}
                label={t.shop.category}
                none={t.notes.allCategories}
                options={page.categories.map((name) => ({
                  value: englishOf(name),
                  label: t.say(name),
                }))}
                value={category}
              />
            )}
            <Button
              disabled={!isOnline}
              onPress={() => void dismiss(everything)}
              title={t.notes.dismissAll}
            />
            {kind === "suggestion" && (
              <Button
                disabled={!isOnline}
                onPress={() => void accept(everything)}
                title={t.notes.acceptAll}
              />
            )}
          </View>
        )}
      </ScrollView>
      {page?.total === 0 && (
        <Text style={styles.empty}>
          {kind === "issue" ? t.notes.noIssues : t.notes.noSuggestions}
        </Text>
      )}
      {page && page.total > 0 && (
        <VirtualizedList
          data={page}
          getItem={itemAt}
          getItemCount={({ total }: NotesList) => total}
          getItemLayout={(_, index) => ({
            length: NOTE_HEIGHT,
            offset: NOTE_HEIGHT * index,
            index,
          })}
          key={category}
          keyExtractor={(item: Item, index) =>
            item ? `${item.row} ${item.note.id}` : `at ${index}`
          }
          onLayout={({ nativeEvent }) => {
            place.current.height = nativeEvent.layout.height;
          }}
          onScroll={({ nativeEvent }: NativeSyntheticEvent<NativeScrollEvent>) => {
            place.current.top = nativeEvent.contentOffset.y;
            follow();
          }}
          renderItem={({ item }: { item: Item }) =>
            item ? (
              <Entry isOnline={isOnline} item={item} jump={jump} workspace={workspace} />
            ) : (
              <Text style={styles.entry}>…</Text>
            )
          }
          scrollEventThrottle={50}
          style={styles.list}
        />
      )}
    </>
  );
}

const Entry = memo(function Entry({
  item: { index, row, text, note },
  jump,
  workspace,
  isOnline,
}: {
  item: ListedNote;
  jump: Jump;
  workspace: Workspace;
  isOnline: boolean;
}) {
  const t = useWords();
  return (
    <View style={styles.entry}>
      <Pressable
        accessibilityRole="button"
        onPress={() => jump({ index, id: row })}
        style={styles.about}
      >
        <Text numberOfLines={1}>
          <Text style={styles.note}>{t.count(index + 1)} </Text>
          <NoteText note={note} shorten={shorten} text={text} />
        </Text>
        <Text numberOfLines={1} style={styles.note}>
          {t.say(note.message)}
        </Text>
      </Pressable>
      <NoteButtons isOnline={isOnline} note={note} row={row} workspace={workspace} />
    </View>
  );
});

// How the last check of each plugin went.
function Checks({ workspace, isOnline }: { workspace: Workspace; isOnline: boolean }) {
  const t = useWords();
  const { checks } = useValue(workspace.review);
  return checks.map((check) => {
    const { status, skipped } = describeCheck(t, check);
    return (
      <View key={check.plugin}>
        <Text
          accessibilityLiveRegion="polite"
          style={[styles.note, check.state === "failed" && styles.failed]}
        >
          {status}
        </Text>
        {check.state === "running" && (
          <View style={styles.actions}>
            <Progress label={t.say(check.title)} percent={(100 * check.done) / check.total} />
            <Button
              disabled={!isOnline}
              onPress={() => workspace.stopCheck(check.plugin)}
              title={t.stop}
            />
          </View>
        )}
        {skipped.map((reason) => (
          <Text key={reason} style={styles.note}>
            {reason}
          </Text>
        ))}
      </View>
    );
  });
}

const styles = StyleSheet.create({
  head: { flexGrow: 0, maxHeight: "50%" },
  tools: { paddingHorizontal: 8, gap: 4 },
  actions: { flexDirection: "row", flexWrap: "wrap", alignItems: "center", gap: 4 },
  list: { flex: 1 },
  empty: { padding: 16 },
  entry: { height: NOTE_HEIGHT, flexDirection: "row", alignItems: "center", paddingHorizontal: 8 },
  about: { flex: 1, minHeight: 44, justifyContent: "center", gap: 2 },
  note: { fontSize: 12, color: "#666", fontVariant: ["tabular-nums"] },
  failed: { color: "crimson" },
});

import {
  describeTime,
  textSlot,
  useIsHeard,
  useIsInConflict,
  useIsMoving,
  useIsPicked,
  useIsSelected,
  usePanel,
  useRow,
  useSlot,
  useView,
  type PluginPanel,
  type SurfaceView,
  type View,
  type Workspace,
} from "@viiiv/client";
import { useWords } from "@viiiv/i18n";
import { rangeAround, visibleRange } from "@viiiv/ui-tree";
import { memo, useSyncExternalStore } from "react";
import {
  ActivityIndicator,
  Pressable,
  StyleSheet,
  Text,
  View as Box,
  VirtualizedList,
  type NativeScrollEvent,
  type NativeSyntheticEvent,
} from "react-native";

import { ROW_HEIGHT, type Editing } from "./editing";
import { Highlight } from "./Highlight";
import { useIsDeclared, type Speakers } from "./host";
import { NoteBadges } from "./Notes";
import { PluginBody } from "./PluginPanels";
import { ShortNames } from "./TreeView";

const LOADED = { buffer: 150, margin: 80 };
// In heights of the list. The Host makes a panel for the marks of each row that is rendered.
const RENDERED = 7;

type Item = { id: number | null };

const itemAt = ({ start, ids }: View, index: number): Item => ({ id: ids[index - start] ?? null });

export function RowList({ editing, speakers }: { editing: Editing; speakers: Speakers }) {
  const { workspace, attach, resize, scroll } = editing;
  const view = useView(workspace.rows);
  const hasMarks = useIsDeclared()("line-row");

  function follow({ nativeEvent }: NativeSyntheticEvent<NativeScrollEvent>) {
    const { contentOffset, layoutMeasurement } = nativeEvent;
    scroll(contentOffset.y);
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
      keyboardShouldPersistTaps="handled"
      // A row that has not arrived has no ID yet.
      keyExtractor={({ id }: Item, index) => (id === null ? `at ${index}` : `${id}`)}
      onLayout={({ nativeEvent }) => resize(nativeEvent.layout.height)}
      onScroll={follow}
      ref={attach}
      renderItem={({ item: { id } }: { item: Item }) =>
        id === null ? (
          <Box style={styles.row}>
            <Text>…</Text>
          </Box>
        ) : (
          <Line editing={editing} hasMarks={hasMarks} id={id} speakers={speakers} />
        )
      }
      scrollEventThrottle={50}
      style={styles.list}
      windowSize={RENDERED}
    />
  );
}

const Line = memo(function Line({
  id,
  editing,
  speakers,
  hasMarks,
}: {
  id: number;
  editing: Editing;
  speakers: Speakers;
  hasMarks: boolean;
}) {
  const t = useWords();
  const { workspace, picks, moves, wanted, press, hold } = editing;
  const { rows, slots, selection, people, playback } = workspace;
  const row = useRow(rows, id);
  const others = useRow(people, id);
  const slot = useSlot(slots, textSlot(id));
  const isSelected = useIsSelected(selection, id);
  const isPicked = useIsPicked(picks, id);
  const isMoving = useIsMoving(moves, id);
  const isInConflict = useIsInConflict(slots, id);
  const isHeard = useIsHeard(playback.current, id);
  const text = (slot?.value as string | undefined) ?? row?.text ?? "";
  const isLine = row?.kind === "line";
  // They are about the text that the Host knows.
  const notes = text === row?.text ? row.notes : undefined;
  return (
    <Pressable
      accessibilityActions={[{ name: "pick", label: t.mobile.pick }]}
      accessibilityRole="button"
      accessibilityState={{ selected: isSelected || isPicked }}
      onAccessibilityAction={() => hold(id)}
      onLongPress={() => hold(id)}
      onPress={() => press(id)}
      style={[
        styles.row,
        isHeard && styles.heard,
        isSelected && styles.selected,
        isPicked && styles.picked,
        isMoving && styles.moving,
      ]}
    >
      <Box style={styles.lead}>
        {isLine && hasMarks && speakers && (
          <Marks id={id} isShort only={speakers} workspace={workspace} />
        )}
        {isPicked && <Text style={styles.check}>✓</Text>}
        {isHeard && (
          <Text accessibilityLabel={t.playback.now} style={styles.playing}>
            ♪
          </Text>
        )}
      </Box>
      <Box style={styles.body}>
        <Text
          numberOfLines={1}
          style={[!isLine && styles.section, slot?.state === "rejected" && styles.rejected]}
        >
          {text === "" ? t.empty : <Highlight notes={notes} text={text} wanted={wanted} />}
        </Text>
        {row?.time && <Text style={styles.time}>{describeTime(row.time)}</Text>}
      </Box>
      {notes && <NoteBadges id={id} notes={notes} />}
      {isInConflict && <Text style={styles.conflict}>{t.mobile.conflictMark}</Text>}
      {others?.map((person) => (
        <Text key={person.id} numberOfLines={1} style={styles.person}>
          {person.name}
        </Text>
      ))}
      {hasMarks && <Marks except={speakers} id={id} workspace={workspace} />}
      <DropLine editing={editing} id={id} />
    </Pressable>
  );
});

// Shows where the next row or the moved ones go.
function DropLine({
  id,
  editing: { target, isPlace, watchPlace },
}: {
  id: number;
  editing: Editing;
}) {
  const isTarget = useIsSelected(target, id);
  const isNext = useSyncExternalStore(watchPlace, () => isPlace(id));
  return (isTarget || isNext) && <Box style={styles.drop} />;
}

function Marks({
  id,
  only,
  except,
  isShort = false,
  workspace,
}: {
  id: number;
  only?: Speakers;
  except?: Speakers;
  isShort?: boolean;
  workspace: Workspace;
}) {
  const panel = usePanel(workspace.panels, "line-row", id);
  return (
    <ShortNames value={isShort}>
      {panel?.plugins
        .filter(({ plugin }) => (only?.includes(plugin) ?? true) && !except?.includes(plugin))
        .map((shown) => (
          <Mark key={shown.plugin} shown={shown} view={panel.view} workspace={workspace} />
        ))}
    </ShortNames>
  );
}

function Mark({
  shown,
  view,
  workspace,
}: {
  shown: PluginPanel;
  view: SurfaceView;
  workspace: Workspace;
}) {
  const t = useWords();
  const audio = shown.tree?.find((node) => node.kind === "audio");
  const hasFailed = !shown.isBusy && shown.error !== null && audio !== undefined;
  return (
    <>
      {shown.isBusy && <ActivityIndicator accessibilityLabel={t.editor.working} size="small" />}
      {hasFailed && (
        <Pressable
          accessibilityHint={t.editor.failedNote(t.why(shown.error))}
          accessibilityRole="button"
          onPress={() => workspace.act(view, shown.plugin, audio.action)}
          style={styles.failed}
        >
          <Text style={styles.rejected}>{t.failed}</Text>
        </Pressable>
      )}
      {/* It stays, because it plays what a person waits for. */}
      <Box style={(shown.isBusy || hasFailed) && styles.hidden}>
        <PluginBody isInline shown={shown} view={view} workspace={workspace} />
      </Box>
    </>
  );
}

const styles = StyleSheet.create({
  list: { flex: 1 },
  row: {
    height: ROW_HEIGHT,
    flexDirection: "row",
    alignItems: "center",
    gap: 8,
    paddingHorizontal: 8,
    overflow: "hidden",
  },
  lead: { width: 28, minHeight: 28, alignItems: "center" },
  check: {
    position: "absolute",
    right: -6,
    bottom: -6,
    width: 18,
    height: 18,
    borderRadius: 9,
    overflow: "hidden",
    textAlign: "center",
    fontSize: 12,
    lineHeight: 18,
    color: "#fff",
    backgroundColor: "steelblue",
  },
  playing: { position: "absolute", left: -6, top: -8, fontSize: 16 },
  body: { flex: 1, gap: 2 },
  time: { fontSize: 12, color: "#666", fontVariant: ["tabular-nums"] },
  person: { maxWidth: 96, paddingHorizontal: 6, fontSize: 12, backgroundColor: "#ffe0b0" },
  conflict: { paddingHorizontal: 6, fontSize: 12, color: "#fff", backgroundColor: "#b85c00" },
  heard: { backgroundColor: "#d9f0e3" },
  selected: { backgroundColor: "#dde8f4" },
  picked: { backgroundColor: "#e8f0d8" },
  moving: { opacity: 0.4 },
  section: { fontWeight: "bold" },
  rejected: { color: "crimson" },
  failed: { minHeight: 44, justifyContent: "center" },
  hidden: { display: "none" },
  drop: {
    position: "absolute",
    left: 0,
    right: 0,
    bottom: 0,
    height: 3,
    backgroundColor: "steelblue",
  },
});

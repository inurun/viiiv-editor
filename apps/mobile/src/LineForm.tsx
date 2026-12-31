import {
  formatTime,
  neighbour,
  textSlot,
  timeSlot,
  usePanel,
  useIsInConflict,
  useSlot,
  useView,
  type Row,
  type Surface,
  type TimeEnd,
  type Workspace,
} from "@viiiv/client";
import { useWords } from "@viiiv/i18n";
import { useEffect, useState } from "react";
import { Button, ScrollView, StyleSheet, Text, TextInput, View } from "react-native";

import { AddSpeakerButton } from "./AddSpeakers";
import { Conflict } from "./Conflict";
import type { Editing } from "./editing";
import { useIsDeclared, type Speakers } from "./host";
import { NoteCards } from "./Notes";
import { LINE_SHEETS } from "./places";
import { PluginPanels } from "./PluginPanels";
import { Sheet } from "./Sheet";
import { Rejection } from "./TreeView";

// A row has one line of text, which the field shows in as many as it needs.
export const inOneLine = (text: string) => text.replace(/[\r\n]+/g, "");

type Props = { row: Row; editing: Editing; speakers: Speakers; isOnline: boolean };

// Edits the selected row below the list, so that the keyboard never hides it.
export function LineForm({ row, editing, speakers, isOnline }: Props) {
  const t = useWords();
  const { workspace, actions } = editing;
  const { slots } = workspace;
  const { id, kind } = row;
  const key = textSlot(id);
  const slot = useSlot(slots, key);
  const isInConflict = useIsInConflict(slots, id);
  const text = (slot?.value as string | undefined) ?? row.text;
  // They are about the text that the Host knows.
  const notes = text === row.text ? row.notes : undefined;
  const isDeclared = useIsDeclared();
  const [isMore, setIsMore] = useState(false);
  // A field that goes away while it has the focus may not tell of its end.
  useEffect(() => () => void slots.commit(key), [slots, key]);
  const form = { workspace, isOnline, row: id, surface: "line-form", shape: "inline" } as const;

  return (
    <ScrollView
      contentContainerStyle={styles.content}
      keyboardShouldPersistTaps="handled"
      style={styles.form}
    >
      <View style={styles.line}>
        <TextInput
          accessibilityLabel={t.editor[kind]}
          editable={isOnline}
          multiline
          onChangeText={(next) => slots.input(key, inOneLine(next))}
          onEndEditing={() => void slots.commit(key)}
          onSubmitEditing={() => {
            void slots.commit(key);
            actions.writeBelow(id, "line");
          }}
          placeholder={t.editor[kind]}
          returnKeyType="next"
          style={[styles.input, kind === "section" && styles.section]}
          submitBehavior="submit"
          value={text}
        />
        <Button onPress={() => actions.select(null)} title={t.close} />
      </View>
      {isInConflict ? (
        <Conflict isOnline={isOnline} row={row} workspace={workspace} />
      ) : (
        <Rejection slotKey={key} slots={slots} />
      )}
      {notes && (
        <NoteCards isOnline={isOnline} notes={notes} row={id} text={text} workspace={workspace} />
      )}
      {kind === "line" && (
        <>
          <View style={styles.wrap}>
            <TimeField
              end="startMs"
              isOnline={isOnline}
              label={t.time.start}
              row={row}
              slots={slots}
            />
            <TimeField end="endMs" isOnline={isOnline} label={t.time.end} row={row} slots={slots} />
          </View>
          {speakers && <PluginPanels {...form} only={speakers} />}
          <PluginPanels {...form} except={speakers} />
        </>
      )}
      <View style={styles.wrap}>
        <Button
          disabled={!isOnline}
          onPress={() => workspace.playback.playFrom(id)}
          title={t.commands["editor.playFromHere"]}
        />
        {kind === "line" && <AddSpeakerButton isOnline={isOnline} workspace={workspace} />}
        {LINE_SHEETS.filter(isDeclared).map((surface) => (
          <SheetButton
            id={id}
            isOnline={isOnline}
            key={surface}
            surface={surface}
            workspace={workspace}
          />
        ))}
        <Button onPress={() => setIsMore(!isMore)} title={t.editor.more} />
      </View>
      {isMore && <More editing={editing} id={id} isOnline={isOnline} />}
    </ScrollView>
  );
}

function More({ id, editing, isOnline }: { id: number; editing: Editing; isOnline: boolean }) {
  const t = useWords();
  const { workspace, actions } = editing;
  const view = useView(workspace.rows);
  const isLoaded = view.ids.includes(id);
  const isDisabled = !isOnline;
  return (
    <View style={styles.wrap}>
      <Button
        disabled={isDisabled}
        onPress={() => actions.writeBelow(id, "line")}
        title={t.commands["editor.insertLineBelow"]}
      />
      <Button
        disabled={isDisabled || !isLoaded}
        onPress={() => actions.writeAbove(id, "line")}
        title={t.commands["editor.insertLineAbove"]}
      />
      <Button
        disabled={isDisabled || !isLoaded}
        onPress={() => actions.writeAbove(id, "section")}
        title={t.commands["editor.insertSectionAbove"]}
      />
      <Button
        disabled={isDisabled}
        onPress={() => actions.writeBelow(id, "section")}
        title={t.editor.addSectionBelow}
      />
      <Button
        disabled={isDisabled || neighbour(view, [id], -1) === null}
        onPress={() => void actions.shift([id], -1)}
        title={t.commands["editor.moveLinesUp"]}
      />
      <Button
        disabled={isDisabled || neighbour(view, [id], 1) === null}
        onPress={() => void actions.shift([id], 1)}
        title={t.commands["editor.moveLinesDown"]}
      />
      <Button
        disabled={isDisabled}
        onPress={() => actions.startMoving([id])}
        title={t.mobile.move}
      />
      <Button
        disabled={isDisabled}
        onPress={() => void actions.duplicate([id])}
        title={t.commands["editor.duplicateLines"]}
      />
      <Button onPress={() => void actions.copy([id])} title={t.copy} />
      <Button
        color="crimson"
        disabled={isDisabled}
        onPress={() => void actions.remove([id])}
        title={t.delete}
      />
    </View>
  );
}

function TimeField({
  row,
  end,
  label,
  slots,
  isOnline,
}: {
  row: Row;
  end: TimeEnd;
  label: string;
  slots: Workspace["slots"];
  isOnline: boolean;
}) {
  const key = timeSlot(row.id, end);
  const slot = useSlot(slots, key);
  useEffect(() => () => void slots.commit(key), [slots, key]);
  return (
    <View style={styles.time}>
      <Text style={styles.note}>{label}</Text>
      <TextInput
        accessibilityLabel={label}
        autoCorrect={false}
        editable={isOnline}
        keyboardType="numbers-and-punctuation"
        onChangeText={(text) => slots.input(key, text)}
        onEndEditing={() => void slots.commit(key)}
        placeholder="0:00.000"
        style={[styles.clock, slot?.state === "rejected" && styles.rejected]}
        value={(slot?.value as string | undefined) ?? formatTime(row.time?.[end])}
      />
      <Rejection slotKey={key} slots={slots} />
    </View>
  );
}

function SheetButton({
  id,
  surface,
  workspace,
  isOnline,
}: {
  id: number;
  surface: Surface;
  workspace: Workspace;
  isOnline: boolean;
}) {
  const t = useWords();
  const [isOpen, setIsOpen] = useState(false);
  const title = t.surfaces[surface];
  const open = () => setIsOpen(true);
  return (
    <>
      {surface === "line-popover" ? (
        <Proposals id={id} open={open} workspace={workspace} />
      ) : (
        <Button onPress={open} title={title} />
      )}
      <Sheet close={() => setIsOpen(false)} isOpen={isOpen} title={title}>
        <ScrollView
          automaticallyAdjustKeyboardInsets
          contentContainerStyle={styles.sheet}
          keyboardShouldPersistTaps="handled"
        >
          <PluginPanels isOnline={isOnline} row={id} surface={surface} workspace={workspace} />
        </ScrollView>
      </Sheet>
    </>
  );
}

// What a plugin proposes for a line is taken or changed in its sheet, and nowhere by itself.
function Proposals({
  id,
  workspace,
  open,
}: {
  id: number;
  workspace: Workspace;
  open: () => void;
}) {
  const t = useWords();
  const panel = usePanel(workspace.panels, "line-popover", id);
  // A plugin that has nothing to say returns an empty stack.
  const count = panel?.plugins.filter(
    ({ tree, error }) => error !== null || (tree?.length ?? 0) > 1,
  ).length;
  if (!count) return null;
  return <Button onPress={open} title={`${t.surfaces["line-popover"]} ${t.count(count)}`} />;
}

const styles = StyleSheet.create({
  form: { flexGrow: 0, maxHeight: "55%", borderTopWidth: 1, borderColor: "#ccc" },
  content: { padding: 8, gap: 8 },
  line: { flexDirection: "row", alignItems: "center", gap: 4 },
  input: {
    flex: 1,
    minHeight: 44,
    maxHeight: 120,
    borderWidth: 1,
    borderColor: "#ccc",
    padding: 8,
  },
  section: { fontWeight: "bold" },
  wrap: { flexDirection: "row", flexWrap: "wrap", alignItems: "center", gap: 4 },
  time: { flexGrow: 1, gap: 2 },
  note: { fontSize: 12, color: "#666" },
  clock: {
    minHeight: 44,
    minWidth: 110,
    borderWidth: 1,
    borderColor: "#ccc",
    padding: 8,
    fontVariant: ["tabular-nums"],
  },
  rejected: { borderColor: "crimson" },
  sheet: { padding: 16, paddingBottom: 48 },
});

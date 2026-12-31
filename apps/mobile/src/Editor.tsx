import {
  usePeople,
  useRow,
  useSelected,
  useValue,
  watchExport,
  watchNotices,
  type Workspace,
} from "@viiiv/client";
import { everywhere, useWords } from "@viiiv/i18n";
import { useDeferredValue, useEffect, useState } from "react";
import { Button, ScrollView, StyleSheet, Text, View } from "react-native";

import { BottomPanel } from "./BottomPanel";
import { Composer } from "./Composer";
import { createEditing, type Editing } from "./editing";
import { ExportButton } from "./ExportSheet";
import { FindBar } from "./FindBar";
import { HostContext, useSpeakers, type Speakers } from "./host";
import { useIsTyping } from "./keyboard";
import { LineForm } from "./LineForm";
import { MoveBar } from "./MoveBar";
import { OutlineButton } from "./OutlineSheet";
import { PanelsButton } from "./PanelsSheet";
import { PlaybackBar } from "./PlaybackBar";
import { RowList } from "./RowList";
import { SelectionBar } from "./SelectionBar";
import type { StoreAccess } from "./StoreView";
import { TextButton } from "./TextSheet";

// `host` is missing while there is only a mock.
export const Editor = ({
  host,
  ...props
}: {
  workspace: Workspace;
  isOnline: boolean;
  host?: StoreAccess;
}) => (
  <HostContext value={host}>
    <Script {...props} />
  </HostContext>
);

function Script({ workspace, isOnline }: { workspace: Workspace; isOnline: boolean }) {
  const [editing] = useState(() => createEditing(workspace));
  const [isFinding, setIsFinding] = useState(false);
  const speakers = useSpeakers();
  const isTyping = useIsTyping();
  const isShowing = useValue(editing.bottom) !== null;
  useEffect(() => editing.follow(), [editing]);
  useEffect(() => workspace.watchVoices(), [workspace]);
  useEffect(
    () =>
      watchExport(workspace.exporting, ({ state, file }) =>
        editing.tell(
          everywhere(({ shell, aside }) =>
            aside(state === "done" ? shell.exportFinished : shell.exportStopped, file),
          ),
        ),
      ),
    [workspace, editing],
  );
  useEffect(() => watchNotices(workspace, editing.tell), [workspace, editing]);
  return (
    <>
      <Toolbar editing={editing} isOnline={isOnline} openFind={() => setIsFinding(true)} />
      {isFinding && (
        <FindBar close={() => setIsFinding(false)} editing={editing} isOnline={isOnline} />
      )}
      <RowList editing={editing} speakers={speakers} />
      {/* The keyboard leaves too little room for the rows otherwise. */}
      {!isTyping && <PlaybackBar editing={editing} isOnline={isOnline} />}
      {isShowing ? (
        <BottomPanel editing={editing} isOnline={isOnline} />
      ) : (
        <Form editing={editing} isOnline={isOnline} speakers={speakers} />
      )}
    </>
  );
}

function Toolbar({
  editing,
  isOnline,
  openFind,
}: {
  editing: Editing;
  isOnline: boolean;
  openFind: () => void;
}) {
  const t = useWords();
  const { workspace, actions, mode, notice } = editing;
  const waiting = useValue(workspace.waiting);
  const error = useValue(workspace.error);
  const { canUndo, canRedo } = useValue(workspace.history);
  const people = usePeople(workspace.people);
  const isWriting = useValue(mode) === "write";
  const news = useValue(notice);

  return (
    <View>
      <ScrollView
        contentContainerStyle={styles.toolbar}
        horizontal
        keyboardShouldPersistTaps="handled"
        showsHorizontalScrollIndicator={false}
      >
        <Text accessibilityLabel={waiting > 0 ? t.mobile.saving : t.mobile.saved}>
          {waiting > 0 ? "…" : "✓"}
        </Text>
        <Button
          disabled={!isOnline || !canUndo}
          onPress={workspace.undo}
          title={t.commands["core.undo"]}
        />
        <Button
          disabled={!isOnline || !canRedo}
          onPress={workspace.redo}
          title={t.commands["core.redo"]}
        />
        <Button
          disabled={!isOnline || !isWriting}
          onPress={actions.write}
          title={t.mobile.addLine}
        />
        <Button disabled={!isWriting} onPress={actions.startPicking} title={t.mobile.pick} />
        <Button onPress={openFind} title={t.find.find} />
        <TextButton isOnline={isOnline} workspace={workspace} />
        <OutlineButton editing={editing} isOnline={isOnline} />
        <ExportButton isOnline={isOnline} workspace={workspace} />
        <PanelsButton isOnline={isOnline} workspace={workspace} />
      </ScrollView>
      {people.length > 0 && (
        <Text style={styles.people}>
          {t.mobile.people(t.list(people.map(({ name, role }) => t.aside(name, t.roles[role]))))}
        </Text>
      )}
      {error !== "" && (
        <Text accessibilityRole="alert" style={styles.error}>
          {t.say(error)}
        </Text>
      )}
      {news !== "" && (
        <Text accessibilityLiveRegion="polite" style={styles.people}>
          {t.say(news)}
        </Text>
      )}
    </View>
  );
}

// The place below the list, which is about what the person does now.
function Form(props: { editing: Editing; speakers: Speakers; isOnline: boolean }) {
  const { mode, workspace } = props.editing;
  const now = useValue(mode);
  // The row shows that it is selected before the form is made.
  const selected = useDeferredValue(useSelected(workspace.selection));
  const row = useRow(workspace.rows, selected);
  if (now === "move") return <MoveBar editing={props.editing} isOnline={props.isOnline} />;
  if (now === "pick") return <SelectionBar {...props} />;
  if (selected === null) return <Composer {...props} />;
  // A reused input could deliver an unconfirmed IME composition to the next row.
  return row && <LineForm {...props} key={selected} row={row} />;
}

const styles = StyleSheet.create({
  toolbar: { alignItems: "center", paddingHorizontal: 4 },
  people: { paddingHorizontal: 8, fontSize: 12, color: "#666" },
  error: { color: "crimson", padding: 8 },
});

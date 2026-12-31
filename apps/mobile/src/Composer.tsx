import {
  createWriter,
  modelOf,
  TOP,
  useNextSpeakers,
  useRow,
  useValue,
  useView,
  type Draft,
  type Kind,
  type Workspace,
} from "@viiiv/client";
import { everywhere, useWords } from "@viiiv/i18n";
import { useEffect, useRef, type ComponentRef } from "react";
import { Button, ScrollView, StyleSheet, Text, TextInput, View } from "react-native";

import { AddSpeakerButton } from "./AddSpeakers";
import type { Editing } from "./editing";
import type { Speakers } from "./host";
import { Toggles } from "./TreeView";

// Writes the next row, and stays open for the ones after it.
export function Composer({
  editing,
  speakers,
  isOnline,
}: {
  editing: Editing;
  speakers: Speakers;
  isOnline: boolean;
}) {
  const t = useWords();
  const { workspace, draft, actions, tell, revealDraft } = editing;
  const { rows } = workspace;
  const field = useRef<ComponentRef<typeof TextInput>>(null);
  const after = useValue(draft.after);
  // Another row may be the model once others are loaded.
  const { total } = useView(rows);
  const text = useValue(draft.text);
  const kind = useValue(draft.kind);
  const place = useRow(rows, after);
  const { add } = createWriter({
    draft,
    workspace,
    onAdded: revealDraft,
    onMissed: (count) => tell(everywhere((words) => words.editor.noSpeaker(count))),
  });
  const kinds: { value: Kind; label: string }[] = [
    { value: "line", label: t.editor.line },
    { value: "section", label: t.editor.section },
  ];

  useEffect(() => {
    const focus = () => {
      if (draft.hasFocus.get()) field.current?.focus();
    };
    focus();
    return draft.hasFocus.subscribe(focus);
  }, [draft]);

  return (
    <ScrollView
      contentContainerStyle={styles.content}
      keyboardShouldPersistTaps="handled"
      style={styles.form}
    >
      <View style={styles.wrap}>
        <Text numberOfLines={1} style={styles.place}>
          {after === null
            ? t.mobile.writesAtEnd
            : after === TOP
              ? t.mobile.writesAtStart
              : t.mobile.writesBelow(place?.text || t.empty)}
        </Text>
        {after !== TOP && total > 0 && (
          <Button onPress={actions.writeAtStart} title={t.mobile.toStart} />
        )}
        {after !== null && <Button onPress={actions.writeAtEnd} title={t.mobile.toEnd} />}
      </View>
      <View style={styles.line}>
        <TextInput
          accessibilityLabel={t.editor.nextLine}
          editable={isOnline}
          onBlur={() => draft.hasFocus.set(false)}
          onChangeText={draft.text.set}
          onFocus={() => draft.hasFocus.set(true)}
          onSubmitEditing={() => void add()}
          placeholder={t.editor[kind]}
          ref={field}
          returnKeyType="send"
          style={[styles.input, kind === "section" && styles.section]}
          submitBehavior="submit"
          value={text}
        />
        <Button
          disabled={!isOnline || text.trim() === ""}
          onPress={() => void add()}
          title={t.add}
        />
      </View>
      <View style={styles.wrap}>
        <Toggles
          label={t.editor.kind}
          onPress={(value) => draft.kind.set(value as Kind)}
          options={kinds}
          values={[kind]}
        />
      </View>
      {kind === "line" && speakers && (
        <View style={styles.wrap}>
          <NextSpeakers
            draft={draft}
            model={modelOf(after, rows)}
            speakers={speakers}
            workspace={workspace}
          />
          <AddSpeakerButton isOnline={isOnline} workspace={workspace} />
        </View>
      )}
    </ScrollView>
  );
}

const NextSpeakers = ({
  draft,
  model,
  speakers,
  workspace,
}: {
  draft: Draft;
  model: number | undefined;
  speakers: readonly string[];
  workspace: Workspace;
}) =>
  useNextSpeakers(workspace, draft, model, speakers).map(({ key, node, values, press }) => (
    <Toggles key={key} label={node.label} onPress={press} options={node.options} values={values} />
  ));

const styles = StyleSheet.create({
  form: { flexGrow: 0, maxHeight: "55%", borderTopWidth: 1, borderColor: "#ccc" },
  content: { padding: 8, gap: 4 },
  place: { flex: 1, fontSize: 12, color: "#666" },
  line: { flexDirection: "row", alignItems: "center", gap: 4 },
  input: { flex: 1, minHeight: 44, borderWidth: 1, borderColor: "#ccc", padding: 8 },
  section: { fontWeight: "bold" },
  wrap: { flexDirection: "row", flexWrap: "wrap", alignItems: "center", gap: 4 },
});

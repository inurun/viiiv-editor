import {
  CHANGES,
  changesOf,
  MAX_DIFFERENCES,
  sidesOf,
  useScriptText,
  type Difference,
  type Plan,
  type ScriptTextEditing,
  type Workspace,
} from "@viiiv/client";
import { useWords } from "@viiiv/i18n";
import { useState } from "react";
import {
  Button,
  Keyboard,
  KeyboardAvoidingView,
  ScrollView,
  StyleSheet,
  Text,
  TextInput,
  View,
} from "react-native";

import { confirm, Failure, useAction } from "./action";
import { Sheet } from "./Sheet";

type Props = { workspace: Workspace; isOnline: boolean };

export function TextButton(props: Props) {
  const t = useWords();
  const [isOpen, setIsOpen] = useState(false);
  return (
    <>
      <Button disabled={!props.isOnline} onPress={() => setIsOpen(true)} title={t.asText.title} />
      {isOpen && <TextSheet {...props} close={() => setIsOpen(false)} />}
    </>
  );
}

// What the Host tells would be behind the keyboard.
const withoutKeyboard = (run: () => void) => () => {
  Keyboard.dismiss();
  run();
};

function TextSheet({ workspace, isOnline, close }: Props & { close: () => void }) {
  const t = useWords();
  const action = useAction();
  const editing = useScriptText(workspace, { ...action, close });
  const { original, isChanged } = editing;
  const leave = () =>
    isChanged ? confirm(t.discard, t.asText.discardNote, close, t.asText.discardTitle) : close();

  return (
    <Sheet close={leave} isOpen title={t.asText.title}>
      <KeyboardAvoidingView behavior="padding" style={styles.content}>
        <View style={styles.actions}>
          <Button onPress={leave} title={t.cancel} />
          <Button
            disabled={!isOnline || !editing.canCheck}
            onPress={withoutKeyboard(editing.check)}
            title={t.asText.check}
          />
          <Button
            disabled={!isOnline || !editing.canApply}
            onPress={withoutKeyboard(editing.apply)}
            title={t.asText.apply}
          />
        </View>
        <ScrollView keyboardShouldPersistTaps="handled" style={styles.told}>
          <Failure error={action.error} />
          {editing.isBehind && (
            <Button disabled={!isOnline} onPress={editing.catchUp} title={t.asText.catchUp} />
          )}
          <Checked editing={editing} />
        </ScrollView>
        {original === null ? (
          action.isPending && <Text>{t.loading}</Text>
        ) : (
          // It keeps a long text by itself, which would be slow to send back with each letter.
          <TextInput
            accessibilityLabel={t.asText.text}
            autoCapitalize="none"
            autoCorrect={false}
            defaultValue={original}
            editable={!action.isPending}
            multiline
            onChangeText={editing.setText}
            spellCheck={false}
            style={styles.text}
            textAlignVertical="top"
          />
        )}
      </KeyboardAvoidingView>
    </Sheet>
  );
}

function Checked({ editing }: { editing: ScriptTextEditing }) {
  const t = useWords();
  const { plan, errors } = editing;
  if (errors.length > 0) {
    return (
      <View style={styles.list}>
        <Text style={styles.strong}>{t.asText.wrong}</Text>
        {errors.map(({ line, reason }) => (
          <View key={line}>
            <Text style={styles.note}>{t.asText.line(line)}</Text>
            <Text numberOfLines={2}>{editing.lineAt(line)}</Text>
            <Text accessibilityRole="alert" style={styles.error}>
              {t.say(reason)}
            </Text>
          </View>
        ))}
      </View>
    );
  }
  return plan ? <Differences plan={plan} /> : <Notation />;
}

function Differences({ plan }: { plan: Plan }) {
  const t = useWords();
  const { differences } = plan;
  if (differences.length === 0) return <Text style={styles.strong}>{t.asText.same}</Text>;
  const counts = CHANGES.flatMap((it) => (plan[it] > 0 ? t.asText[it](plan[it]) : []));
  return (
    <View style={styles.list}>
      <Text style={styles.strong}>{t.list(counts)}</Text>
      {differences.map((it) => {
        const marks = changesOf(it).map((mark) => t.asText.marks[mark]);
        const where = it.line === undefined ? [] : [t.asText.line(it.line)];
        return (
          <View key={`${it.line ?? ""}/${it.row ?? ""}`}>
            <Text style={styles.note}>{t.list([...marks, ...where])}</Text>
            <Sides difference={it} />
          </View>
        );
      })}
      {differences.length >= MAX_DIFFERENCES && (
        <Text style={styles.note}>{t.asText.first(MAX_DIFFERENCES)}</Text>
      )}
    </View>
  );
}

function Sides({ difference }: { difference: Difference }) {
  const { before, after } = sidesOf(useWords(), difference);
  return (
    <>
      {before !== null && <Text style={styles.before}>{before}</Text>}
      {after !== null && <Text>{after}</Text>}
    </>
  );
}

function Notation() {
  const { asText } = useWords();
  const forms = [
    [asText.named, asText.namedNote],
    [asText.unnamed, asText.unnamedNote],
    [asText.next, asText.nextNote],
    [asText.section, asText.sectionNote],
  ];
  return (
    <View style={styles.list}>
      {forms.map(([form, note]) => (
        <View key={form}>
          <Text>{form}</Text>
          <Text style={styles.note}>{note}</Text>
        </View>
      ))}
      <Text style={styles.note}>{asText.keeps}</Text>
    </View>
  );
}

const styles = StyleSheet.create({
  content: { flex: 1, paddingHorizontal: 16, paddingBottom: 24, gap: 8 },
  actions: { flexDirection: "row", flexWrap: "wrap", justifyContent: "flex-end", gap: 8 },
  told: { flexGrow: 0, maxHeight: "40%" },
  list: { gap: 8 },
  text: { flex: 1, padding: 10, fontSize: 16, borderWidth: 1, borderColor: "#ccc" },
  strong: { fontWeight: "bold" },
  note: { fontSize: 12, color: "#666" },
  before: { color: "#666", textDecorationLine: "line-through" },
  error: { color: "crimson" },
});

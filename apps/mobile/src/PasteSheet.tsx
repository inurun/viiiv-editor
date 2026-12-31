import {
  knownSpeaker,
  NEW_SPEAKER,
  NOT_SPEAKER,
  usePaste,
  type Cast,
  type Entry,
  type Pasted,
  type PasteChoice,
  type Workspace,
} from "@viiiv/client";
import { useWords } from "@viiiv/i18n";
import { randomUUID } from "expo-crypto";
import { Button, ScrollView, StyleSheet, Text, View } from "react-native";

import { Failure, useAction } from "./action";
import { Picker } from "./Select";
import { Sheet } from "./Sheet";

const MAX_SHOWN = 50;

type Props = {
  workspace: Workspace;
  isOnline: boolean;
  close: () => void;
  // Takes those that were added out of `pasted`, and throws why others were not.
  put: (entries: readonly Entry[], cast: Cast | null) => Promise<void>;
};

// What was pasted stays here if it is refused, since nothing else has it.
export const PasteSheet = ({ pasted, ...props }: Props & { pasted: readonly Pasted[] | null }) => {
  const t = useWords();
  return (
    <Sheet close={props.close} isOpen={pasted !== null} title={t.paste.title}>
      {pasted && <Review {...props} pasted={pasted} />}
    </Sheet>
  );
};

function Review({
  pasted,
  workspace,
  isOnline,
  close,
  put,
}: Props & { pasted: readonly Pasted[] }) {
  const t = useWords();
  const { run, error, isPending } = useAction();
  const { speakers, choices, choose, entries, add } = usePaste({
    pasted,
    workspace,
    uuid: randomUUID,
    put,
  });
  const options = [
    ...speakers.map(({ value, label }) => ({ value: knownSpeaker(value), label })),
    { value: NEW_SPEAKER, label: t.paste.newSpeaker },
    { value: NOT_SPEAKER, label: t.paste.notSpeaker },
  ];

  return (
    <ScrollView contentContainerStyle={styles.content}>
      {choices.map(([name, choice]) => (
        <View key={name} style={styles.line}>
          <Text style={styles.name}>{name}</Text>
          <Picker
            choose={(value) => choose(name, value as PasteChoice)}
            label={t.paste.speakerFor(name)}
            options={options}
            value={choice}
          />
        </View>
      ))}
      <View style={styles.line}>
        <Button onPress={close} title={t.cancel} />
        <Button
          disabled={!isOnline || isPending}
          onPress={() => run(add)}
          title={t.addCount(entries.length)}
        />
      </View>
      <Failure error={error} />
      {entries.slice(0, MAX_SHOWN).map(({ kind, text, speaker }, at) => (
        // Nothing in the list has a state of its own.
        // oxlint-disable-next-line react/no-array-index-key
        <View key={at} style={styles.line}>
          {speaker !== undefined && <Text style={styles.speaker}>{speaker}</Text>}
          <Text style={[styles.text, kind === "section" && styles.section]}>{text}</Text>
        </View>
      ))}
      {entries.length > MAX_SHOWN && (
        <Text style={styles.note}>{t.paste.more(entries.length - MAX_SHOWN)}</Text>
      )}
    </ScrollView>
  );
}

const styles = StyleSheet.create({
  content: { padding: 16, paddingBottom: 48, gap: 8 },
  line: { flexDirection: "row", alignItems: "center", gap: 8 },
  name: { flex: 1, fontWeight: "bold" },
  speaker: { maxWidth: 96, paddingHorizontal: 6, fontSize: 12, backgroundColor: "#eee" },
  text: { flex: 1 },
  section: { fontWeight: "bold" },
  note: { fontSize: 12, color: "#666" },
});

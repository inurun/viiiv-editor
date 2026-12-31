import { initialOf, useCasting, type Workspace } from "@viiiv/client";
import { useWords } from "@viiiv/i18n";
import { randomUUID } from "expo-crypto";
import { useState } from "react";
import { Button, FlatList, Pressable, StyleSheet, Text, TextInput, View } from "react-native";

import { Failure, useAction } from "./action";
import { usePluginNames } from "./host";
import { PluginBody } from "./PluginPanels";
import { Sheet } from "./Sheet";

type Props = { workspace: Workspace; isOnline: boolean; close: () => void };

export function AddSpeakerButton(props: Omit<Props, "close">) {
  const t = useWords();
  const [isOpen, setIsOpen] = useState(false);
  return (
    <>
      <Button onPress={() => setIsOpen(true)} title={t.cast.add} />
      <AddSpeakers {...props} close={() => setIsOpen(false)} isOpen={isOpen} />
    </>
  );
}

export const AddSpeakers = ({ isOpen, ...props }: Props & { isOpen: boolean }) => {
  const t = useWords();
  return (
    <Sheet close={props.close} isOpen={isOpen} title={t.cast.addTitle}>
      <Picker {...props} />
    </Sheet>
  );
};

function Picker({ workspace, isOnline, close }: Props) {
  const t = useWords();
  const names = usePluginNames();
  const casting = useCasting(workspace, randomUUID);
  const { run, error, isPending } = useAction();
  const { view, from, rows } = casting;
  if (!view) return <Text style={styles.empty}>{t.loading}</Text>;
  const filters = [
    { plugin: null, label: t.all },
    ...casting.sources.map(({ plugin }) => ({ plugin, label: names(plugin) })),
  ];
  return (
    <View style={styles.picker}>
      <TextInput
        accessibilityLabel={t.cast.searchOrName}
        autoCorrect={false}
        onChangeText={casting.setQuery}
        onSubmitEditing={casting.pickFirst}
        placeholder={t.cast.searchOrName}
        style={styles.search}
        submitBehavior="submit"
        value={casting.query}
      />
      <View style={styles.filters}>
        {filters.map(({ plugin, label }) => (
          <Pressable
            accessibilityRole="radio"
            accessibilityState={{ checked: plugin === from }}
            key={plugin ?? ""}
            onPress={() => casting.setFrom(plugin)}
            style={[styles.filter, plugin === from && styles.picked]}
          >
            <Text>{label}</Text>
          </Pressable>
        ))}
      </View>
      {/* Above the list, where the keyboard never hides it. */}
      <Failure error={error} />
      <Button
        disabled={!isOnline || !casting.canAdd || isPending}
        onPress={() =>
          run(async () => {
            await casting.add();
            close();
          })
        }
        title={t.addCount(casting.count)}
      />
      <FlatList
        automaticallyAdjustKeyboardInsets
        data={rows}
        keyExtractor={({ key }) => key}
        keyboardShouldPersistTaps="handled"
        ListEmptyComponent={
          <Text style={styles.empty}>
            {casting.hasVoices ? t.nothingFound : t.cast.noVoices}
            {"\n"}
            {t.cast.noVoicesNote}
          </Text>
        }
        ListFooterComponent={
          <View>
            {casting.others.map((source) => (
              <PluginBody key={source.plugin} shown={source} view={view} workspace={workspace} />
            ))}
          </View>
        }
        renderItem={({ item: { pick, isPicked } }) => (
          <Pressable
            accessibilityRole="checkbox"
            accessibilityState={{ checked: isPicked }}
            onPress={() => casting.toggle(pick)}
            style={[styles.voice, isPicked && styles.picked]}
          >
            <Text style={styles.initial}>{isPicked ? "✓" : initialOf(pick.name)}</Text>
            <Text numberOfLines={1} style={styles.name}>
              {pick.name}
            </Text>
            <Text style={styles.note}>
              {pick.plugin === null ? t.cast.nameOnly : names(pick.plugin)}
            </Text>
          </Pressable>
        )}
        style={styles.voices}
      />
    </View>
  );
}

const styles = StyleSheet.create({
  picker: { flex: 1, padding: 16, paddingTop: 0, paddingBottom: 32, gap: 8 },
  search: { minHeight: 44, borderWidth: 1, borderColor: "#ccc", padding: 8 },
  filters: { flexDirection: "row", flexWrap: "wrap" },
  filter: { minHeight: 44, justifyContent: "center", paddingHorizontal: 12 },
  voices: { flex: 1 },
  voice: {
    minHeight: 48,
    flexDirection: "row",
    alignItems: "center",
    gap: 8,
    paddingHorizontal: 8,
  },
  picked: { backgroundColor: "#dde8f4" },
  initial: { width: 28, textAlign: "center" },
  name: { flex: 1 },
  note: { fontSize: 12, color: "#666" },
  empty: { padding: 16 },
});

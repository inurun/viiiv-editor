import { countMatches, useFind, type Find, type Jump } from "@viiiv/client";
import { useWords } from "@viiiv/i18n";
import { useEffect, useState } from "react";
import { Button, FlatList, Pressable, StyleSheet, Text, TextInput, View } from "react-native";

import { Failure, useAction } from "./action";
import type { Editing } from "./editing";
import { Marked } from "./Highlight";
import { Sheet } from "./Sheet";

export function FindBar({
  editing: { workspace, wanted, jump },
  isOnline,
  close,
}: {
  editing: Editing;
  isOnline: boolean;
  close: () => void;
}) {
  const t = useWords();
  const find = useFind(workspace, jump, useAction());
  const [isReplacing, setIsReplacing] = useState(false);
  const [isListed, setIsListed] = useState(false);
  const { matches, at, found } = find;
  const current = matches?.[at];
  const canReplace = isOnline && find.canReplace && current !== undefined;
  useEffect(() => {
    wanted.set(found);
    return () => wanted.set("");
  }, [wanted, found]);

  return (
    <View style={styles.bar}>
      <View style={styles.line}>
        <TextInput
          accessibilityLabel={t.find.find}
          autoCapitalize="none"
          autoCorrect={false}
          autoFocus
          editable={isOnline}
          onChangeText={find.setQuery}
          onSubmitEditing={find.next}
          placeholder={t.find.find}
          returnKeyType="search"
          style={styles.input}
          submitBehavior="submit"
          value={find.query}
        />
        <Text accessibilityLiveRegion="polite" style={styles.note}>
          {matches && (matches.length === 0 ? "0" : `${at + 1}/${countMatches(t.count, matches)}`)}
        </Text>
        <Button onPress={close} title={t.close} />
      </View>
      <View style={styles.buttons}>
        <Button disabled={!current} onPress={() => find.step(-1)} title={t.find.previous} />
        <Button
          disabled={!isOnline || find.query === "" || find.isPending}
          onPress={find.next}
          title={t.find.next}
        />
        <Button disabled={!current} onPress={() => setIsListed(true)} title={t.find.showAll} />
        <Button onPress={() => setIsReplacing(!isReplacing)} title={t.find.replace} />
      </View>
      {isReplacing && (
        <>
          <TextInput
            accessibilityLabel={t.find.replaceWith}
            autoCapitalize="none"
            autoCorrect={false}
            onChangeText={find.setReplacement}
            placeholder={t.find.replaceWith}
            style={styles.input}
            value={find.replacement}
          />
          <View style={styles.buttons}>
            <Button
              disabled={!canReplace}
              onPress={() => current && find.replace(current)}
              title={t.mobile.replaceThis}
            />
            <Button disabled={!canReplace} onPress={find.replaceAll} title={t.find.replaceAll} />
          </View>
        </>
      )}
      <Failure error={find.error} />
      <Sheet
        close={() => setIsListed(false)}
        isOpen={isListed}
        title={t.find.results(countMatches(t.count, matches ?? []))}
      >
        <Results
          canReplace={canReplace}
          find={find}
          jump={(match) => {
            setIsListed(false);
            jump(match);
          }}
        />
      </Sheet>
    </View>
  );
}

function Results({ find, jump, canReplace }: { find: Find; jump: Jump; canReplace: boolean }) {
  const t = useWords();
  return (
    <FlatList
      data={find.matches ?? []}
      keyExtractor={({ id }) => `${id}`}
      ListEmptyComponent={<Text style={styles.empty}>{t.nothingFound}</Text>}
      renderItem={({ item }) => (
        <View style={styles.match}>
          <Pressable accessibilityRole="button" onPress={() => jump(item)} style={styles.jump}>
            <Text style={styles.note}>{t.count(item.index + 1)}</Text>
            <Text numberOfLines={2} style={styles.text}>
              <Marked query={find.found} text={item.text || t.empty} />
            </Text>
          </Pressable>
          <Button
            disabled={!canReplace}
            onPress={() => find.replace(item)}
            title={t.find.replace}
          />
        </View>
      )}
    />
  );
}

const styles = StyleSheet.create({
  bar: { padding: 8, gap: 4, borderBottomWidth: 1, borderColor: "#ccc" },
  line: { flexDirection: "row", alignItems: "center", gap: 8 },
  input: {
    flexGrow: 1,
    flexShrink: 1,
    minHeight: 44,
    borderWidth: 1,
    borderColor: "#ccc",
    padding: 8,
  },
  note: { fontSize: 12, color: "#666", fontVariant: ["tabular-nums"] },
  buttons: { flexDirection: "row", flexWrap: "wrap", alignItems: "center", gap: 4 },
  match: { flexDirection: "row", alignItems: "center", paddingHorizontal: 16 },
  jump: { flex: 1, minHeight: 48, flexDirection: "row", alignItems: "center", gap: 8 },
  text: { flex: 1 },
  empty: { padding: 16 },
});

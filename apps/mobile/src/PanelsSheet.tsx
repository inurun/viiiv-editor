import type { Surface, Workspace } from "@viiiv/client";
import { useWords } from "@viiiv/i18n";
import { useState } from "react";
import { Button, Pressable, ScrollView, StyleSheet, Text, View } from "react-native";

import { AddSpeakers } from "./AddSpeakers";
import { useIsDeclared, useSpeakers } from "./host";
import { TABS } from "./places";
import { PluginPanels } from "./PluginPanels";
import { Sheet } from "./Sheet";

// Everything that plugins show about the Script and not about one line.
export function PanelsButton({ workspace, isOnline }: { workspace: Workspace; isOnline: boolean }) {
  const t = useWords();
  const [isOpen, setIsOpen] = useState(false);
  return (
    <>
      <Button onPress={() => setIsOpen(true)} title={t.mobile.panels} />
      <Sheet close={() => setIsOpen(false)} isOpen={isOpen} title={t.mobile.panels}>
        <Panels isOnline={isOnline} workspace={workspace} />
      </Sheet>
    </>
  );
}

function Panels({ workspace, isOnline }: { workspace: Workspace; isOnline: boolean }) {
  const t = useWords();
  const isDeclared = useIsDeclared();
  const speakers = useSpeakers();
  const [chosen, setChosen] = useState<Surface | null>(null);
  const [isAdding, setIsAdding] = useState(false);
  const tabs = TABS.filter(isDeclared);
  const surface = tabs.find((name) => name === chosen) ?? tabs[0];
  return (
    <>
      <View style={styles.tabs}>
        {tabs.map((name) => (
          <Pressable
            accessibilityRole="tab"
            accessibilityState={{ selected: name === surface }}
            key={name}
            onPress={() => setChosen(name)}
            style={[styles.tab, name === surface && styles.chosen]}
          >
            <Text>{t.surfaces[name]}</Text>
          </Pressable>
        ))}
      </View>
      <ScrollView
        automaticallyAdjustKeyboardInsets
        contentContainerStyle={styles.panel}
        keyboardShouldPersistTaps="handled"
      >
        {surface === "speaker-picker" && (
          <Button onPress={() => setIsAdding(true)} title={t.scriptPage.findVoices} />
        )}
        {surface ? (
          <PluginPanels
            isOnline={isOnline}
            key={surface}
            only={surface === "speaker-picker" ? speakers : undefined}
            row={null}
            surface={surface}
            workspace={workspace}
          />
        ) : (
          <Text>{t.plugin.nothingHere}</Text>
        )}
      </ScrollView>
      <AddSpeakers
        close={() => setIsAdding(false)}
        isOnline={isOnline}
        isOpen={isAdding}
        workspace={workspace}
      />
    </>
  );
}

const styles = StyleSheet.create({
  tabs: { flexDirection: "row", flexWrap: "wrap", paddingHorizontal: 8 },
  tab: { minHeight: 44, justifyContent: "center", paddingHorizontal: 12 },
  chosen: { backgroundColor: "#dde8f4" },
  panel: { padding: 16, gap: 8 },
});

import { useValue } from "@viiiv/client";
import { useWords } from "@viiiv/i18n";
import type { RemoteHost } from "@viiiv/remote";
import { useState, type ReactNode } from "react";
import { Button, ScrollView, StyleSheet, Text, View } from "react-native";

import { AccountButton } from "./AccountView";
import { confirm } from "./action";
import { deviceName, forget } from "./connection";
import { HostContext, useIsDeclared } from "./host";
import { LanguageButton } from "./LanguageButton";
import { PluginPanels } from "./PluginPanels";
import { Sheet } from "./Sheet";

type Props = { host: RemoteHost; isOnline: boolean };

export function SettingsButton({ host, isOnline, isHidden }: Props & { isHidden: boolean }) {
  const t = useWords();
  const [isOpen, setIsOpen] = useState(false);
  return (
    <>
      {!isHidden && <Button onPress={() => setIsOpen(true)} title={t.settings} />}
      <Sheet close={() => setIsOpen(false)} isOpen={isOpen} title={t.settings}>
        <HostContext value={host}>
          <Settings host={host} isOnline={isOnline} />
        </HostContext>
      </Sheet>
    </>
  );
}

const Section = ({ title, children }: { title: string; children: ReactNode }) => (
  <View style={styles.section}>
    <Text accessibilityRole="header" style={styles.title}>
      {title}
    </Text>
    {children}
  </View>
);

function Settings({ host, isOnline }: Props) {
  const t = useWords();
  const access = useValue(host.access);
  const workspace = useValue(host.workspace);
  const state = useValue(host.state);
  const hasPages = useIsDeclared()("plugin-page");
  const isOwner = access?.role === "owner";
  const project = access?.projects.find(({ id }) => id === workspace?.at.projectId);
  return (
    <ScrollView
      automaticallyAdjustKeyboardInsets
      contentContainerStyle={styles.content}
      keyboardShouldPersistTaps="handled"
    >
      {project && (
        <Section title={t.settingsPage.ofProject(t.say(project.name))}>
          <Text>{t.scripts(project.scripts.length)}</Text>
          {isOwner && hasPages && workspace && (
            <PluginPanels
              isOnline={isOnline}
              row={null}
              surface="plugin-page"
              workspace={workspace}
            />
          )}
        </Section>
      )}
      {isOwner && (
        <Section title={t.mobile.ofPc}>
          <View style={styles.actions}>
            <AccountButton host={host} isOnline={isOnline} />
          </View>
          <Text style={styles.note}>{t.mobile.shareOnPc}</Text>
        </Section>
      )}
      <Section title={t.mobile.thisDevice}>
        <Text>{access ? t.aside(deviceName(), t.roles[access.role]) : deviceName()}</Text>
        <Text style={styles.note}>
          {state === "online" ? t.mobile.online : t.mobile.notConnected}
        </Text>
        <View style={styles.actions}>
          <LanguageButton />
          <Button
            color="crimson"
            onPress={() => confirm(t.remove, t.mobile.unpairNote, forget, t.mobile.unpairTitle)}
            title={t.mobile.unpair}
          />
        </View>
      </Section>
    </ScrollView>
  );
}

const styles = StyleSheet.create({
  content: { padding: 16, paddingBottom: 48, gap: 24 },
  section: { gap: 8 },
  title: { fontSize: 16, fontWeight: "bold" },
  actions: { flexDirection: "row", flexWrap: "wrap", alignItems: "center", gap: 4 },
  note: { fontSize: 12, color: "#666" },
});

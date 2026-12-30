import { useValue } from "@viiiv/client";
import { currentWords, useWords } from "@viiiv/i18n";
import type { RemoteHost } from "@viiiv/remote";
import { Alert, Button, StyleSheet, Text, View } from "react-native";

import { AccountButton } from "./AccountView";
import { forget } from "./connection";
import { Editor } from "./Editor";
import { LanguageButton } from "./LanguageButton";
import { ScriptButton } from "./ScriptPicker";
import { StoreButton } from "./StoreView";

function confirm() {
  const t = currentWords();
  Alert.alert(t.mobile.unpairTitle, t.mobile.unpairNote, [
    { text: t.cancel, style: "cancel" },
    { text: t.remove, style: "destructive", onPress: forget },
  ]);
}

export function Remote({ host }: { host: RemoteHost }) {
  const t = useWords();
  const state = useValue(host.state);
  const access = useValue(host.access);
  const workspace = useValue(host.workspace);
  const notice = useValue(host.notice);
  const isOnline = state === "online";
  const isOwner = access?.role === "owner";

  return (
    <>
      <View style={styles.status}>
        <Text accessibilityLiveRegion="polite" style={styles.state}>
          {isOnline && access ? t.aside(t.mobile.online, t.roles[access.role]) : t.mobile[state]}
        </Text>
        {isOwner && <AccountButton host={host} isOnline={isOnline} />}
        {isOwner && <StoreButton host={host} isOnline={isOnline} />}
        <LanguageButton />
        <Button onPress={state === "refused" ? forget : confirm} title={t.mobile.unpair} />
      </View>
      {access && <ScriptButton host={host} isOnline={isOnline} />}
      {notice !== "" && (
        <Text accessibilityRole="alert" style={styles.notice}>
          {t.say(notice)}
        </Text>
      )}
      {workspace ? (
        <Editor
          host={host}
          isOnline={isOnline}
          key={`${workspace.at.projectId}/${workspace.at.scriptId}`}
          workspace={workspace}
        />
      ) : (
        isOnline && <Text style={styles.empty}>{t.mobile.chooseScript}</Text>
      )}
    </>
  );
}

const styles = StyleSheet.create({
  status: { flexDirection: "row", flexWrap: "wrap", alignItems: "center", paddingLeft: 8 },
  state: { flex: 1 },
  notice: { padding: 8, color: "crimson" },
  empty: { padding: 8 },
});

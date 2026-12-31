import { useValue } from "@viiiv/client";
import { currentWords, useWords } from "@viiiv/i18n";
import type { RemoteHost } from "@viiiv/remote";
import type { ReactNode } from "react";
import { Alert, Button, StyleSheet, Text, View } from "react-native";

import { AccountButton } from "./AccountView";
import { forget } from "./connection";
import { Editor } from "./Editor";
import { useIsTyping } from "./keyboard";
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
  const isTyping = useIsTyping() && workspace !== null;
  const isOnline = state === "online";
  const isOwner = access?.role === "owner";

  return (
    <>
      {/* The keyboard leaves too little room for the rows otherwise. A sheet that is open stays with its button. */}
      <View style={styles.status}>
        {!isTyping && (
          <Text accessibilityLiveRegion="polite" style={styles.state}>
            {isOnline
              ? access
                ? t.aside(t.mobile.online, t.roles[access.role])
                : t.mobile.online
              : state === "connecting" && !access
                ? t.mobile.connecting
                : t.mobile.notConnected}
          </Text>
        )}
        {isOwner && <AccountButton host={host} isHidden={isTyping} isOnline={isOnline} />}
        {isOwner && <StoreButton host={host} isHidden={isTyping} isOnline={isOnline} />}
        <LanguageButton isHidden={isTyping} />
        {state !== "refused" && !isTyping && <Button onPress={confirm} title={t.mobile.unpair} />}
      </View>
      {state === "connecting" && access && (
        <Banner note={t.mobile.reconnectNote} title={t.join.connecting} />
      )}
      {state === "refused" && (
        <Banner note={t.mobile.refused} title={t.join.refused}>
          <Button onPress={forget} title={t.mobile.pairAgain} />
        </Banner>
      )}
      {access && <ScriptButton host={host} isHidden={isTyping} isOnline={isOnline} />}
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

const Banner = ({
  title,
  note,
  children,
}: {
  title: string;
  note: string;
  children?: ReactNode;
}) => (
  <View accessibilityRole="alert" style={styles.banner}>
    <Text style={styles.title}>{title}</Text>
    <Text>{note}</Text>
    {children}
  </View>
);

const styles = StyleSheet.create({
  status: { flexDirection: "row", flexWrap: "wrap", alignItems: "center", paddingLeft: 8 },
  state: { flexGrow: 1 },
  banner: { padding: 8, gap: 2, backgroundColor: "#fff1d6" },
  title: { fontWeight: "bold" },
  notice: { padding: 8, color: "crimson" },
  empty: { padding: 8 },
});

import { ROLES, useValue } from "@viiiv/client";
import type { RemoteHost } from "@viiiv/remote";
import { Alert, Button, StyleSheet, Text, View } from "react-native";

import { AccountButton } from "./AccountView";
import { forget } from "./connection";
import { Editor } from "./Editor";
import { ScriptButton } from "./ScriptPicker";
import { StoreButton } from "./StoreView";

const STATES = {
  connecting: "PC に接続しています…",
  online: "接続中",
  refused: "PC に拒否されました。PC で新しいコードを作り、Pairing し直してください。",
};

const confirm = () =>
  Alert.alert("この端末の鍵を消しますか？", "もう一度使うには Pairing が必要です。", [
    { text: "やめる", style: "cancel" },
    { text: "消す", style: "destructive", onPress: forget },
  ]);

export function Remote({ host }: { host: RemoteHost }) {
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
          {STATES[state]}
          {isOnline && access && `（${ROLES[access.role]}）`}
        </Text>
        {isOwner && <AccountButton host={host} isOnline={isOnline} />}
        {isOwner && <StoreButton host={host} isOnline={isOnline} />}
        <Button onPress={state === "refused" ? forget : confirm} title="Pairing を解除" />
      </View>
      {access && <ScriptButton host={host} isOnline={isOnline} />}
      {notice !== "" && (
        <Text accessibilityRole="alert" style={styles.notice}>
          {notice}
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
        isOnline && <Text style={styles.empty}>Script を選んでください。</Text>
      )}
    </>
  );
}

const styles = StyleSheet.create({
  status: { flexDirection: "row", alignItems: "center", paddingLeft: 8 },
  state: { flex: 1 },
  notice: { padding: 8, color: "crimson" },
  empty: { padding: 8 },
});

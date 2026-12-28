import { useValue } from "@viiiv/client";
import type { RemoteHost } from "@viiiv/remote";
import { Alert, Button, StyleSheet, Text, View } from "react-native";

import { AccountButton } from "./AccountView";
import { forget } from "./connection";
import { Editor } from "./Editor";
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
  const workspace = useValue(host.workspace);

  return (
    <>
      <View style={styles.status}>
        <Text accessibilityLiveRegion="polite" style={styles.state}>
          {STATES[state]}
        </Text>
        <AccountButton host={host} isOnline={state === "online"} />
        <StoreButton host={host} isOnline={state === "online"} />
        <Button onPress={state === "refused" ? forget : confirm} title="Pairing を解除" />
      </View>
      {workspace ? (
        <Editor
          host={host}
          isOnline={state === "online"}
          key={workspace.id}
          workspace={workspace}
        />
      ) : (
        state === "online" && <Text style={styles.empty}>PC で Script を開いてください。</Text>
      )}
    </>
  );
}

const styles = StyleSheet.create({
  status: { flexDirection: "row", alignItems: "center", paddingLeft: 8 },
  state: { flex: 1 },
  empty: { padding: 8 },
});

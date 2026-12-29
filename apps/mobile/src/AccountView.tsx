import { describeProblem, PLANS, RETURN_NOTE, SIGN_OUT_NOTE, useValue } from "@viiiv/client";
import type { RemoteHost } from "@viiiv/remote";
import { useState } from "react";
import { Button, ScrollView, StyleSheet, Text, TextInput } from "react-native";

import { confirm, Failure, useAction } from "./action";
import { Sheet } from "./Sheet";
import { openAccountPage, signIn } from "./signIn";

type AccountAccess = Pick<RemoteHost, "state" | "account" | "accountManager">;

type Action = ReturnType<typeof useAction>;

type Props = { host: AccountAccess; isOnline: boolean };

export function AccountButton({ host, isOnline }: Props) {
  const [isOpen, setIsOpen] = useState(false);
  const account = useValue(host.account);
  return (
    <>
      <Button disabled={!account} onPress={() => setIsOpen(true)} title="アカウント" />
      <Sheet close={() => setIsOpen(false)} isOpen={isOpen} title="PC のアカウント">
        <AccountView host={host} isOnline={isOnline} />
      </Sheet>
    </>
  );
}

function AccountView({ host, isOnline }: Props) {
  const account = useValue(host.account);
  const action = useAction();
  if (!account) return null;
  const { accountManager: manager } = host;
  const { isSigningIn, problem } = account;
  const shown = action.error || (action.isPending ? null : problem);
  return (
    <ScrollView
      automaticallyAdjustKeyboardInsets
      contentContainerStyle={styles.account}
      keyboardShouldPersistTaps="handled"
    >
      {!isOnline && <Text accessibilityRole="alert">PC に接続していません。</Text>}
      <Text>プラン：{PLANS[account.plan]}</Text>
      {account.plan !== "none" ? (
        <>
          <Text>{account.email}</Text>
          <Button
            disabled={action.isPending || !isOnline}
            onPress={() => action.run(manager.refresh)}
            title="プランを更新"
          />
          <Button
            disabled={action.isPending}
            onPress={() => action.run(openAccountPage)}
            title="アカウントの画面をブラウザで開く"
          />
          <Button
            disabled={action.isPending || !isOnline}
            onPress={() => confirm("ログアウト", SIGN_OUT_NOTE, () => action.run(manager.signOut))}
            title="ログアウト"
          />
        </>
      ) : isSigningIn ? (
        <Waiting action={action} host={host} isOnline={isOnline} />
      ) : (
        <Button
          disabled={action.isPending || !isOnline}
          onPress={() => action.run(() => signIn(host))}
          title="ブラウザでログイン"
        />
      )}
      {shown !== null && <Failure error={describeProblem(shown)} />}
    </ScrollView>
  );
}

function Waiting({ action, host, isOnline }: Props & { action: Action }) {
  const [url, setUrl] = useState("");
  const { accountManager: manager } = host;
  const isBlocked = action.isPending || !isOnline;
  return (
    <>
      <Text>ブラウザでログインを続けてください。</Text>
      <Button
        disabled={isBlocked}
        onPress={() => action.run(() => signIn(host))}
        title="もう一度ブラウザを開く"
      />
      <Text>{RETURN_NOTE}</Text>
      <TextInput
        accessibilityLabel="ログイン用の URL"
        autoCapitalize="none"
        autoCorrect={false}
        onChangeText={setUrl}
        placeholder="ログイン用の URL"
        style={styles.input}
        value={url}
      />
      <Button
        disabled={isBlocked || url.trim() === ""}
        onPress={() => action.run(() => manager.finishSignIn(url.trim()))}
        title="ログイン"
      />
      <Button
        disabled={!isOnline}
        onPress={() => action.run(manager.cancelSignIn)}
        title="やめる"
      />
    </>
  );
}

const styles = StyleSheet.create({
  account: { gap: 16, paddingHorizontal: 16, paddingBottom: 32 },
  input: { borderWidth: 1, borderColor: "#ccc", padding: 8 },
});

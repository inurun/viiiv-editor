import { describeProblem, useValue } from "@viiiv/client";
import { useWords } from "@viiiv/i18n";
import type { RemoteHost } from "@viiiv/remote";
import { useState } from "react";
import { Button, ScrollView, StyleSheet, Text, TextInput } from "react-native";

import { confirm, Failure, useAction } from "./action";
import { Sheet } from "./Sheet";
import { openAccountPage, signIn } from "./signIn";

type AccountAccess = Pick<RemoteHost, "state" | "account" | "accountManager">;

type Action = ReturnType<typeof useAction>;

type Props = { host: AccountAccess; isOnline: boolean };

export function AccountButton({
  host,
  isOnline,
  isHidden = false,
}: Props & { isHidden?: boolean }) {
  const t = useWords();
  const [isOpen, setIsOpen] = useState(false);
  const account = useValue(host.account);
  return (
    <>
      {!isHidden && (
        <Button disabled={!account} onPress={() => setIsOpen(true)} title={t.account.title} />
      )}
      <Sheet close={() => setIsOpen(false)} isOpen={isOpen} title={t.mobile.pcAccount}>
        <AccountView host={host} isOnline={isOnline} />
      </Sheet>
    </>
  );
}

function AccountView({ host, isOnline }: Props) {
  const t = useWords();
  const account = useValue(host.account);
  const action = useAction();
  if (!account) return null;
  const { accountManager: manager } = host;
  const { isSigningIn, problem } = account;
  const shown = action.error ?? (action.isPending ? null : problem);
  return (
    <ScrollView
      automaticallyAdjustKeyboardInsets
      contentContainerStyle={styles.account}
      keyboardShouldPersistTaps="handled"
    >
      {!isOnline && <Text accessibilityRole="alert">{t.mobile.notConnected}</Text>}
      <Text>{t.mobile.plan(t.account.plans[account.plan])}</Text>
      {account.plan !== "none" ? (
        <>
          <Text>{account.email}</Text>
          <Button
            disabled={action.isPending || !isOnline}
            onPress={() => action.run(manager.refresh)}
            title={t.account.refresh}
          />
          <Button
            disabled={action.isPending}
            onPress={() => action.run(openAccountPage)}
            title={t.mobile.openAccountPage}
          />
          <Button
            disabled={action.isPending || !isOnline}
            onPress={() =>
              confirm(t.account.signOut, t.account.signOutNote, () => action.run(manager.signOut))
            }
            title={t.account.signOut}
          />
        </>
      ) : isSigningIn ? (
        <Waiting action={action} host={host} isOnline={isOnline} />
      ) : (
        <Button
          disabled={action.isPending || !isOnline}
          onPress={() => action.run(() => signIn(host))}
          title={t.account.signInWith}
        />
      )}
      {shown !== null && <Failure error={describeProblem(t, shown)} />}
    </ScrollView>
  );
}

function Waiting({ action, host, isOnline }: Props & { action: Action }) {
  const t = useWords();
  const [url, setUrl] = useState("");
  const { accountManager: manager } = host;
  const isBlocked = action.isPending || !isOnline;
  return (
    <>
      <Text>{t.account.continueIn}</Text>
      <Button
        disabled={isBlocked}
        onPress={() => action.run(() => signIn(host))}
        title={t.account.openAgain}
      />
      <Text>{t.account.returnNote}</Text>
      <TextInput
        accessibilityLabel={t.account.signInUrl}
        autoCapitalize="none"
        autoCorrect={false}
        onChangeText={setUrl}
        placeholder={t.account.signInUrl}
        style={styles.input}
        value={url}
      />
      <Button
        disabled={isBlocked || url.trim() === ""}
        onPress={() => action.run(() => manager.finishSignIn(url.trim()))}
        title={t.account.signIn}
      />
      <Button
        disabled={!isOnline}
        onPress={() => action.run(manager.cancelSignIn)}
        title={t.cancel}
      />
    </>
  );
}

const styles = StyleSheet.create({
  account: { gap: 16, paddingHorizontal: 16, paddingBottom: 32 },
  input: { borderWidth: 1, borderColor: "#ccc", padding: 8 },
});

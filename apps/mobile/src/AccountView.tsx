import {
  describeProblem,
  PLANS,
  SIGN_OUT_NOTE,
  useValue,
  type AccountManager,
  type SignIn,
} from "@viiiv/client";
import type { RemoteHost } from "@viiiv/remote";
import { useState } from "react";
import { Button, ScrollView, StyleSheet, Text, TextInput, type TextInputProps } from "react-native";

import { confirm, Failure, useAction } from "./action";
import { Sheet } from "./Sheet";

type AccountAccess = Pick<RemoteHost, "account" | "accountManager">;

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
  const { signIn, problem } = account;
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
            disabled={action.isPending || !isOnline}
            onPress={() => confirm("ログアウト", SIGN_OUT_NOTE, () => action.run(manager.signOut))}
            title="ログアウト"
          />
        </>
      ) : signIn ? (
        <Waiting action={action} isOnline={isOnline} manager={manager} signIn={signIn} />
      ) : (
        <Start action={action} isOnline={isOnline} manager={manager} />
      )}
      {shown !== null && <Failure error={describeProblem(shown)} />}
    </ScrollView>
  );
}

type FormProps = { action: Action; isOnline: boolean; manager: AccountManager };

function Start({ action, isOnline, manager }: FormProps) {
  return (
    <>
      <Field
        action={action}
        autoComplete="email"
        isOnline={isOnline}
        keyboardType="email-address"
        label="メールアドレス"
        send={manager.startEmail}
        submit="コードを送る"
      />
      <Button
        disabled={action.isPending || !isOnline}
        onPress={() => action.run(manager.startGoogle)}
        title="PC のブラウザを開いて Google でログイン"
      />
    </>
  );
}

function Waiting({ action, isOnline, manager, signIn }: FormProps & { signIn: SignIn }) {
  return (
    <>
      {signIn.type === "google" ? (
        <Text>PC のブラウザでログインを続けてください。</Text>
      ) : (
        <>
          <Text>{signIn.email} に 6 桁のコードを送りました。10 分以内に入力してください。</Text>
          <Field
            action={action}
            autoComplete="one-time-code"
            isOnline={isOnline}
            keyboardType="number-pad"
            label="コード"
            send={manager.verifyEmail}
            submit="ログイン"
          />
          <Button
            disabled={action.isPending || !isOnline}
            onPress={() => action.run(() => manager.startEmail(signIn.email))}
            title="もう一度送る"
          />
        </>
      )}
      <Button
        disabled={!isOnline}
        onPress={() => action.run(manager.cancelSignIn)}
        title="やめる"
      />
    </>
  );
}

type FieldProps = Pick<TextInputProps, "autoComplete" | "keyboardType"> & {
  action: Action;
  isOnline: boolean;
  label: string;
  submit: string;
  send: (value: string) => Promise<void>;
};

function Field({ action, isOnline, label, submit, send, ...input }: FieldProps) {
  const [value, setValue] = useState("");
  const isBlocked = action.isPending || !isOnline || value.trim() === "";
  return (
    <>
      <TextInput
        {...input}
        accessibilityLabel={label}
        autoCapitalize="none"
        autoCorrect={false}
        onChangeText={setValue}
        placeholder={label}
        style={styles.input}
        value={value}
      />
      <Button
        disabled={isBlocked}
        onPress={() => action.run(() => send(value.trim()))}
        title={submit}
      />
    </>
  );
}

const styles = StyleSheet.create({
  account: { gap: 16, paddingHorizontal: 16, paddingBottom: 32 },
  input: { borderWidth: 1, borderColor: "#ccc", padding: 8 },
});

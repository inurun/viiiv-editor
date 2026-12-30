import { useValue } from "@viiiv/client";
import { useWords } from "@viiiv/i18n";
import { useState } from "react";
import { Button, KeyboardAvoidingView, StyleSheet } from "react-native";

import { connection, pair } from "./src/connection";
import { Editor } from "./src/Editor";
import "./src/language";
import { createMock } from "./src/mock";
import { PairingView } from "./src/PairingView";
import { Remote } from "./src/Remote";

type Mock = ReturnType<typeof createMock>;

export function App() {
  const t = useWords();
  const host = useValue(connection);
  const [mock, setMock] = useState<Mock | null>(null);

  return (
    <KeyboardAvoidingView behavior="padding" style={styles.container}>
      {mock ? (
        <Editor isOnline workspace={mock} />
      ) : host ? (
        <Remote host={host} />
      ) : (
        <>
          <PairingView pair={pair} />
          {__DEV__ && <Button onPress={() => setMock(createMock())} title={t.mobile.tryMock} />}
        </>
      )}
    </KeyboardAvoidingView>
  );
}

const styles = StyleSheet.create({
  container: { flex: 1, paddingTop: 48, backgroundColor: "#fff" },
});

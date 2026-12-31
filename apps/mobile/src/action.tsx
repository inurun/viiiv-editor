import { currentWords, useWords } from "@viiiv/i18n";
import { useState } from "react";
import { Alert, StyleSheet, Text } from "react-native";

export function useAction() {
  const [isPending, setIsPending] = useState(false);
  const [error, setError] = useState<unknown>(null);
  function run(action: () => Promise<unknown>) {
    setIsPending(true);
    setError(null);
    action()
      .catch(setError)
      .finally(() => setIsPending(false));
  }
  return { isPending, error, run };
}

export const Failure = ({ error }: { error: unknown }) => {
  const t = useWords();
  return (
    error !== null && (
      <Text accessibilityRole="alert" style={styles.error}>
        {t.why(error)}
      </Text>
    )
  );
};

// Tells what is about to happen before it does.
export const confirm = (label: string, note: string, run: () => void) =>
  Alert.alert(label, note, [
    { text: currentWords().cancel, style: "cancel" },
    { text: label, style: "destructive", onPress: run },
  ]);

const styles = StyleSheet.create({ error: { color: "crimson" } });

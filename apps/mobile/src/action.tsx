import { useState } from "react";
import { Alert, StyleSheet, Text } from "react-native";

export function useAction() {
  const [isPending, setIsPending] = useState(false);
  const [error, setError] = useState("");
  function run(action: () => Promise<void>) {
    setIsPending(true);
    setError("");
    action()
      .catch((reason) => setError(String(reason)))
      .finally(() => setIsPending(false));
  }
  return { isPending, error, run };
}

export const Failure = ({ error }: { error: string }) =>
  error !== "" && (
    <Text accessibilityRole="alert" style={styles.error}>
      {error}
    </Text>
  );

// Tells what is about to happen before it does.
export const confirm = (label: string, note: string, run: () => void) =>
  Alert.alert(label, note, [
    { text: "やめる", style: "cancel" },
    { text: label, style: "destructive", onPress: run },
  ]);

const styles = StyleSheet.create({ error: { color: "crimson" } });

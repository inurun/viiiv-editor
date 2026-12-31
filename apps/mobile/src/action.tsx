import { currentWords, useWords } from "@viiiv/i18n";
import { useEffect, useEffectEvent, useState } from "react";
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

// The answer to the latest question, which is asked again with each new `key`.
// The one before stays until then, and also if the question fails.
export function useAnswer<T>(ask: (key: string) => Promise<T>, key: string) {
  const [answer, setAnswer] = useState<T | null>(null);
  const [error, setError] = useState<unknown>(null);
  const askNow = useEffectEvent(ask);
  useEffect(() => {
    let isLatest = true;
    askNow(key).then(
      (next) => {
        if (!isLatest) return;
        setAnswer(next);
        setError(null);
      },
      (reason: unknown) => {
        if (isLatest) setError(reason);
      },
    );
    return () => {
      isLatest = false;
    };
  }, [key]);
  return { answer, error };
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
export const confirm = (label: string, note: string, run: () => void, title = label) =>
  Alert.alert(title, note, [
    { text: currentWords().cancel, style: "cancel" },
    { text: label, style: "destructive", onPress: run },
  ]);

const styles = StyleSheet.create({ error: { color: "crimson" } });

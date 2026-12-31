import { useWords } from "@viiiv/i18n";
import { useState } from "react";
import { Button, StyleSheet, TextInput, View } from "react-native";

import { Failure, useAction } from "./action";

// Asks for a name and keeps it until it was taken.
export function NameForm({
  label,
  initial = "",
  submit,
  isOnline,
  take,
}: {
  label: string;
  initial?: string;
  // What the button says. It makes something if this is missing.
  submit?: string;
  isOnline: boolean;
  take: (name: string) => Promise<unknown>;
}) {
  const t = useWords();
  const [name, setName] = useState(initial);
  const action = useAction();
  const wanted = name.trim();
  return (
    <View>
      <View style={styles.line}>
        <TextInput
          accessibilityLabel={submit ? label : t.mobile.nameOf(label)}
          onChangeText={setName}
          placeholder={label}
          style={styles.input}
          value={name}
        />
        <Button
          accessibilityLabel={submit ?? t.mobile.createOf(label)}
          disabled={!isOnline || action.isPending || wanted === "" || wanted === initial}
          onPress={() =>
            action.run(async () => {
              await take(wanted);
              setName(initial);
            })
          }
          title={submit ?? t.create}
        />
      </View>
      <Failure error={action.error} />
    </View>
  );
}

const styles = StyleSheet.create({
  line: { flexDirection: "row", alignItems: "center", gap: 8 },
  input: { flex: 1, minHeight: 44, borderWidth: 1, borderColor: "#ccc", padding: 8 },
});

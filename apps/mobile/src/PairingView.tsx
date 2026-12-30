import { everywhere, useWords } from "@viiiv/i18n";
import { readPairingCode, type Pairing } from "@viiiv/remote";
import { CameraView, useCameraPermissions } from "expo-camera";
import { getRandomBytes } from "expo-crypto";
import { useState } from "react";
import { Button, StyleSheet, Text, TextInput, View } from "react-native";

import { LanguageButton } from "./LanguageButton";

export function PairingView({ pair }: { pair: (pairing: Pairing) => void }) {
  const t = useWords();
  const [code, setCode] = useState("");
  const [error, setError] = useState<unknown>(null);
  const [isScanning, setIsScanning] = useState(false);
  const [, requestCamera] = useCameraPermissions();

  function read(text: string) {
    try {
      pair(readPairingCode(text, getRandomBytes));
    } catch (reason) {
      setError(reason);
    }
  }

  async function scan() {
    setError(null);
    const { granted } = await requestCamera();
    setIsScanning(granted);
    if (!granted) setError(everywhere((words) => words.mobile.noCamera));
  }

  return (
    <View style={styles.pairing}>
      <Text accessibilityRole="header" style={styles.title}>
        {t.mobile.pairTitle}
      </Text>
      <Text>{t.mobile.pairHowTo}</Text>
      {isScanning ? (
        <CameraView
          barcodeScannerSettings={{ barcodeTypes: ["qr"] }}
          onBarcodeScanned={({ data }) => read(data)}
          style={styles.camera}
        />
      ) : (
        <Button onPress={() => void scan()} title={t.mobile.scan} />
      )}
      <TextInput
        accessibilityLabel={t.mobile.pairingCode}
        autoCapitalize="none"
        autoCorrect={false}
        onChangeText={setCode}
        placeholder="viiiv1:…"
        style={styles.input}
        value={code}
      />
      <Button disabled={code.trim() === ""} onPress={() => read(code)} title={t.mobile.pair} />
      {error !== null && (
        <Text accessibilityRole="alert" style={styles.error}>
          {t.why(error)}
        </Text>
      )}
      <LanguageButton />
    </View>
  );
}

const styles = StyleSheet.create({
  pairing: { padding: 16, gap: 16 },
  title: { fontSize: 20, fontWeight: "bold" },
  camera: { height: 320 },
  input: { borderWidth: 1, borderColor: "#ccc", padding: 8 },
  error: { color: "crimson" },
});

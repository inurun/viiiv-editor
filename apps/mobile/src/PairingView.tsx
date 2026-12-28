import { PairingCodeError, readPairingCode, type Pairing } from "@viiiv/remote";
import { CameraView, useCameraPermissions } from "expo-camera";
import { getRandomBytes } from "expo-crypto";
import { useState } from "react";
import { Button, StyleSheet, Text, TextInput, View } from "react-native";

export function PairingView({ pair }: { pair: (pairing: Pairing) => void }) {
  const [code, setCode] = useState("");
  const [error, setError] = useState("");
  const [isScanning, setIsScanning] = useState(false);
  const [, requestCamera] = useCameraPermissions();

  function read(text: string) {
    try {
      pair(readPairingCode(text, getRandomBytes));
    } catch (reason) {
      setError(reason instanceof PairingCodeError ? reason.message : String(reason));
    }
  }

  async function scan() {
    setError("");
    const { granted } = await requestCamera();
    setIsScanning(granted);
    if (!granted) setError("カメラを使えません。コードを貼り付けてください。");
  }

  return (
    <View style={styles.pairing}>
      <Text accessibilityRole="header" style={styles.title}>
        PC と Pairing する
      </Text>
      <Text>
        PC の viiiv で「端末と招待」から「招待コードを作る」を押し、表示されたコードを読み取ります。
      </Text>
      {isScanning ? (
        <CameraView
          barcodeScannerSettings={{ barcodeTypes: ["qr"] }}
          onBarcodeScanned={({ data }) => read(data)}
          style={styles.camera}
        />
      ) : (
        <Button onPress={() => void scan()} title="QR コードを読み取る" />
      )}
      <TextInput
        accessibilityLabel="Pairing コード"
        autoCapitalize="none"
        autoCorrect={false}
        onChangeText={setCode}
        placeholder="viiiv1:…"
        style={styles.input}
        value={code}
      />
      <Button
        disabled={code.trim() === ""}
        onPress={() => read(code)}
        title="コードで Pairing する"
      />
      {error !== "" && (
        <Text accessibilityRole="alert" style={styles.error}>
          {error}
        </Text>
      )}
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

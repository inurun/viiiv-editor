import type { ReactNode } from "react";
import { Button, Modal, Platform, StyleSheet, Text, View } from "react-native";

type Props = { title: string; isOpen: boolean; close: () => void; children: ReactNode };

export const Sheet = ({ title, isOpen, close, children }: Props) => (
  <Modal
    animationType="slide"
    onRequestClose={close}
    presentationStyle="pageSheet"
    visible={isOpen}
  >
    <View style={styles.header}>
      <Text accessibilityRole="header" style={styles.title}>
        {title}
      </Text>
      <Button onPress={close} title="閉じる" />
    </View>
    {children}
  </Modal>
);

const styles = StyleSheet.create({
  header: {
    flexDirection: "row",
    alignItems: "center",
    justifyContent: "space-between",
    padding: 16,
    // The sheet covers the whole screen on Android.
    paddingTop: Platform.OS === "android" ? 48 : 16,
  },
  title: { fontSize: 16, fontWeight: "bold" },
});

import { StyleSheet, View } from "react-native";

export const Progress = ({ label, percent }: { label: string; percent: number }) => (
  <View
    accessibilityLabel={label}
    accessibilityRole="progressbar"
    accessibilityValue={{ min: 0, max: 100, now: Math.round(percent) }}
    accessible
    style={styles.track}
  >
    <View style={[styles.done, { width: `${percent}%` }]} />
  </View>
);

const styles = StyleSheet.create({
  track: { flex: 1, height: 8, backgroundColor: "#eee" },
  done: { height: "100%", backgroundColor: "steelblue" },
});

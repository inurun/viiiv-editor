import { useAudio, useSlot } from "@viiiv/client";
import {
  barAt,
  paint,
  slotValue,
  valueAt,
  type Slots,
  type UiNode,
  type UiTree,
} from "@viiiv/ui-tree";
import { Button, StyleSheet, Text, View, type GestureResponderEvent } from "react-native";
import { useRef } from "react";

import { Select } from "./Select";

type Props<Kind extends UiNode["kind"]> = {
  node: Extract<UiNode, { kind: Kind }>;
  slots: Slots;
};

export function TreeView({
  tree,
  node: given,
  slots,
  act,
  play,
}: {
  tree: UiTree;
  node?: UiNode;
  slots: Slots;
  act: (action: string) => void;
  play: (artifact: string) => void;
}) {
  const node = given ?? tree.root;
  switch (node.kind) {
    case "stack":
      return (
        <View style={[styles.stack, node.direction === "row" && styles.row]}>
          {tree.children.get(node.id)?.map((child) => (
            <TreeView act={act} key={child.id} node={child} play={play} slots={slots} tree={tree} />
          ))}
        </View>
      );
    case "text":
      return <Text>{node.text}</Text>;
    case "button":
      return <Button onPress={() => act(node.action)} title={node.label} />;
    case "slider":
      return <Slider node={node} slots={slots} />;
    case "select":
      return (
        <View>
          <Select node={node} slots={slots} />
          <Rejection slotKey={node.slot} slots={slots} />
        </View>
      );
    case "canvas":
      return <Bars node={node} slots={slots} />;
    case "audio":
      return <AudioButton act={act} node={node} play={play} />;
  }
}

function AudioButton({
  node,
  act,
  play,
}: {
  node: Extract<UiNode, { kind: "audio" }>;
  act: (action: string) => void;
  play: (artifact: string) => void;
}) {
  const { label, press } = useAudio(node, act, play);
  return <Button onPress={press} title={label} />;
}

function useDrag(slots: Slots, key: string, move: (x: number, y: number) => void) {
  const commit = () => void slots.commit(key);
  const follow = (event: GestureResponderEvent) =>
    move(event.nativeEvent.locationX, event.nativeEvent.locationY);
  return {
    onStartShouldSetResponder: () => true,
    onResponderTerminationRequest: () => false,
    onResponderGrant(event: GestureResponderEvent) {
      follow(event);
      // Keeps the panel around it from scrolling on Android.
      return true;
    },
    onResponderMove: follow,
    onResponderRelease: commit,
    onResponderTerminate: commit,
  };
}

function Slider({ node, slots }: Props<"slider">) {
  const slot = useSlot(slots, node.slot);
  const width = useRef(1);
  const value = slotValue(slot, node.value, node.fallback);
  const drag = useDrag(slots, node.slot, (x) =>
    slots.input(node.slot, valueAt(x / width.current, node.min, node.max)),
  );
  return (
    <View style={styles.slider}>
      <View
        {...drag}
        onLayout={(event) => (width.current = event.nativeEvent.layout.width)}
        style={styles.track}
      >
        <View
          pointerEvents="none"
          style={[styles.fill, { width: `${((value - node.min) / (node.max - node.min)) * 100}%` }]}
        />
      </View>
      <Rejection slots={slots} slotKey={node.slot} />
    </View>
  );
}

const HEIGHT = 160;

function Bars({ node, slots }: Props<"canvas">) {
  const slot = useSlot(slots, node.slot);
  const width = useRef(1);
  const values = slotValue(slot, node.values, node.fallback);
  const drag = useDrag(slots, node.slot, (x, y) => {
    const current = slotValue(slots.get(node.slot), node.values, node.fallback);
    const value = valueAt(1 - y / HEIGHT, node.min, node.max);
    slots.input(node.slot, paint(current, barAt(x, width.current, current.length), value));
  });
  return (
    <View>
      <View
        {...drag}
        onLayout={(event) => (width.current = event.nativeEvent.layout.width)}
        style={styles.bars}
      >
        {values.map((value, at) => (
          <View key={at} pointerEvents="none" style={styles.column}>
            <View
              style={[
                styles.bar,
                slot?.state === "rejected" && styles.rejected,
                { height: ((value - node.min) / (node.max - node.min)) * HEIGHT },
              ]}
            />
          </View>
        ))}
      </View>
      <View style={styles.labels}>
        {node.labels.map((label, at) => (
          <Text key={at} style={styles.label}>
            {label}
          </Text>
        ))}
      </View>
      <Rejection slots={slots} slotKey={node.slot} />
    </View>
  );
}

export function Rejection({ slots, slotKey }: { slots: Slots; slotKey: string }) {
  const slot = useSlot(slots, slotKey);
  if (slot?.state !== "rejected") return null;
  return <Button onPress={() => slots.discard(slotKey)} title={`${slot.reason}（破棄）`} />;
}

const styles = StyleSheet.create({
  stack: { gap: 8 },
  row: { flexDirection: "row", flexWrap: "wrap", alignItems: "center" },
  slider: { flex: 1 },
  track: { height: 44, backgroundColor: "#eee" },
  fill: { height: "100%", backgroundColor: "steelblue" },
  bars: { flexDirection: "row", height: HEIGHT },
  column: { flex: 1, justifyContent: "flex-end", paddingHorizontal: 1 },
  bar: { backgroundColor: "steelblue" },
  rejected: { backgroundColor: "crimson" },
  labels: { flexDirection: "row" },
  label: { flex: 1, textAlign: "center", fontSize: 10 },
});

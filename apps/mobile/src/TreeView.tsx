import { formatTime, isPositionSlot, useAudio, useSlot } from "@viiiv/client";
import { useWords } from "@viiiv/i18n";
import {
  barAt,
  paint,
  slotValue,
  toggled,
  valueAt,
  type Slots,
  type UiNode,
  type UiTree,
} from "@viiiv/ui-tree";
import {
  Button,
  Pressable,
  StyleSheet,
  Switch as NativeSwitch,
  Text,
  TextInput,
  View,
  type GestureResponderEvent,
} from "react-native";
import { useEffect, useRef } from "react";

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
    case "switch":
      return <Switch node={node} slots={slots} />;
    case "toggle-group":
      return <ToggleGroup node={node} slots={slots} />;
    case "text-field":
      return <TextField key={node.slot} node={node} slots={slots} />;
  }
}

function Switch({ node, slots }: Props<"switch">) {
  const slot = useSlot(slots, node.slot);
  return (
    <View style={[styles.stack, styles.row]}>
      <NativeSwitch
        accessibilityLabel={node.label}
        onValueChange={(value) => {
          slots.input(node.slot, value);
          void slots.commit(node.slot);
        }}
        value={slotValue<boolean>(slot, node.value)}
      />
      <Text>{node.label}</Text>
      <Rejection slots={slots} slotKey={node.slot} />
    </View>
  );
}

function ToggleGroup({ node, slots }: Props<"toggle-group">) {
  const slot = useSlot(slots, node.slot);
  const values = slotValue<readonly string[]>(slot, node.values, []);
  return (
    <View style={[styles.stack, styles.row]}>
      <Text>{node.label}</Text>
      {node.options.map(({ value, label }) => (
        <Pressable
          accessibilityRole="button"
          accessibilityState={{ selected: values.includes(value) }}
          key={value}
          onPress={() => {
            slots.input(node.slot, toggled(node, values, value));
            void slots.commit(node.slot);
          }}
          style={[styles.toggle, values.includes(value) && styles.on]}
        >
          <Text>{label}</Text>
        </Pressable>
      ))}
      <Rejection slots={slots} slotKey={node.slot} />
    </View>
  );
}

function TextField({ node, slots }: Props<"text-field">) {
  const { slot: key, label, placeholder, isMultiline } = node;
  const slot = useSlot(slots, key);
  // A field that goes away while it has the focus may not tell of its end.
  useEffect(() => () => void slots.commit(key), [slots, key]);
  return (
    <View>
      <Text style={styles.caption}>{label}</Text>
      <TextInput
        accessibilityLabel={label}
        autoCapitalize="none"
        autoCorrect={false}
        multiline={isMultiline}
        onChangeText={(text) => slots.input(key, text)}
        onEndEditing={() => void slots.commit(key)}
        placeholder={placeholder}
        style={[styles.field, isMultiline && styles.multiline]}
        value={slotValue<string>(slot, node.value)}
      />
      <Rejection slots={slots} slotKey={key} />
    </View>
  );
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
      {isPositionSlot(node.slot) && <Text>{formatTime(value)}</Text>}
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
  const t = useWords();
  const slot = useSlot(slots, slotKey);
  if (slot?.state !== "rejected") return null;
  return (
    <Button onPress={() => slots.discard(slotKey)} title={t.aside(t.why(slot.reason), t.discard)} />
  );
}

const styles = StyleSheet.create({
  stack: { gap: 8 },
  row: { flexDirection: "row", flexWrap: "wrap", alignItems: "center" },
  toggle: {
    minHeight: 44,
    justifyContent: "center",
    paddingHorizontal: 12,
    backgroundColor: "#eee",
  },
  on: { backgroundColor: "#dde8f4" },
  caption: { fontSize: 12, color: "#666" },
  field: { minWidth: 96, minHeight: 44, borderWidth: 1, borderColor: "#ccc", padding: 8 },
  multiline: { maxHeight: 120 },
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

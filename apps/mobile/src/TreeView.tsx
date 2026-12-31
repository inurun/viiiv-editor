import {
  formatTime,
  initialOf,
  isPositionSlot,
  MixedSlots,
  Played,
  retrySlot,
  rowOfNode,
  useAudio,
  useIsHeard,
  useSlot,
  type Selection,
} from "@viiiv/client";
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
  type AccessibilityActionEvent,
  type GestureResponderEvent,
} from "react-native";
import { createContext, use, useEffect, useRef, type ReactNode } from "react";

import { Select } from "./Select";

type Props<Kind extends UiNode["kind"]> = {
  node: Extract<UiNode, { kind: Kind }>;
  slots: Slots;
};

// Tells that there is only room for a mark, such as in a row.
export const ShortNames = createContext(false);

const Mixed = ({ slot }: { slot: string }) => {
  const t = useWords();
  return use(MixedSlots).has(slot) ? <Text style={styles.caption}>{t.plugin.mixed}</Text> : null;
};

function Caption({ text }: { text: string }) {
  if (!use(ShortNames)) return <Text>{text}</Text>;
  return (
    <Text accessibilityLabel={text} style={styles.short}>
      {initialOf(text)}
    </Text>
  );
}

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
        <Stack node={node}>
          {tree.children.get(node.id)?.map((child) => (
            <TreeView act={act} key={child.id} node={child} play={play} slots={slots} tree={tree} />
          ))}
        </Stack>
      );
    case "text":
      return <Caption text={node.text} />;
    case "button":
      return <Button onPress={() => act(node.action)} title={node.label} />;
    case "slider":
      return <Slider node={node} slots={slots} />;
    case "select":
      return <SelectSlot node={node} slots={slots} />;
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

type StackProps = { node: Extract<UiNode, { kind: "stack" }>; children: ReactNode };

function Stack({ node, children }: StackProps) {
  const played = use(Played);
  const row = played && rowOfNode(node.id);
  if (played && row !== null) {
    return (
      <HeardStack current={played.playback.current} node={node} row={row}>
        {children}
      </HeardStack>
    );
  }
  return <View style={[styles.stack, node.direction === "row" && styles.row]}>{children}</View>;
}

// The row that is heard now stands out.
function HeardStack({
  node,
  children,
  current,
  row,
}: StackProps & { current: Selection; row: number }) {
  const isHeard = useIsHeard(current, row);
  return (
    <View
      accessibilityState={{ selected: isHeard }}
      style={[styles.stack, node.direction === "row" && styles.row, isHeard && styles.heard]}
    >
      {children}
    </View>
  );
}

function SelectSlot({ node, slots }: Props<"select">) {
  const t = useWords();
  const isMixed = use(MixedSlots).has(node.slot);
  return (
    <View>
      <Select node={node} none={isMixed ? t.plugin.mixed : t.none} slots={slots} />
      <Rejection slotKey={node.slot} slots={slots} />
    </View>
  );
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
      <Mixed slot={node.slot} />
      <Rejection slots={slots} slotKey={node.slot} />
    </View>
  );
}

export const Toggles = ({
  label,
  options,
  values,
  onPress,
}: {
  label: string;
  options: readonly { value: string; label: string }[];
  values: readonly string[];
  onPress: (value: string) => void;
}) => (
  <>
    <Text>{label}</Text>
    {options.map((option) => (
      <Pressable
        accessibilityRole="button"
        accessibilityState={{ selected: values.includes(option.value) }}
        key={option.value}
        onPress={() => onPress(option.value)}
        style={[styles.toggle, values.includes(option.value) && styles.on]}
      >
        <Text>{option.label}</Text>
      </Pressable>
    ))}
  </>
);

function ToggleGroup({ node, slots }: Props<"toggle-group">) {
  const slot = useSlot(slots, node.slot);
  const values = slotValue<readonly string[]>(slot, node.values, []);
  // Only shown. What a person presses applies to all rows and starts from nothing.
  const used = use(MixedSlots).get(node.slot);
  return (
    <View style={[styles.stack, styles.row]}>
      <Toggles
        label={node.label}
        onPress={(value) => {
          slots.input(node.slot, toggled(node, values, value));
          void slots.commit(node.slot);
        }}
        options={node.options}
        values={slot ? values : (used ?? values)}
      />
      <Mixed slot={node.slot} />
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
      <Mixed slot={key} />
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
  if (use(ShortNames)) {
    return (
      <Pressable
        accessibilityLabel={label}
        accessibilityRole="button"
        onPress={press}
        style={styles.play}
      >
        <Text>▶</Text>
      </Pressable>
    );
  }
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
  const t = useWords();
  const slot = useSlot(slots, node.slot);
  const width = useRef(1);
  const value = slotValue(slot, node.value, node.fallback);
  const isPosition = isPositionSlot(node.slot);
  // The plugin knows only of the times and not how long the sounds are.
  const length = use(Played)?.lengthMs ?? 0;
  const { min } = node;
  const max = isPosition ? Math.max(node.max, length, value) : node.max;
  const drag = useDrag(slots, node.slot, (x) =>
    slots.input(node.slot, valueAt(x / width.current, min, max)),
  );
  function step({ nativeEvent: { actionName } }: AccessibilityActionEvent) {
    const by = (max - min) / STEPS;
    const next = actionName === "increment" ? value + by : value - by;
    slots.input(node.slot, Math.min(Math.max(next, min), max));
    void slots.commit(node.slot);
  }
  return (
    <View style={styles.slider}>
      <View
        {...drag}
        accessibilityActions={[{ name: "increment" }, { name: "decrement" }]}
        accessibilityLabel={isPosition ? t.plugin.position : t.plugin.value}
        accessibilityRole="adjustable"
        accessibilityValue={{ text: isPosition ? formatTime(value) : value.toFixed(2) }}
        accessible
        onAccessibilityAction={step}
        onLayout={(event) => (width.current = event.nativeEvent.layout.width)}
        style={styles.track}
      >
        <View
          pointerEvents="none"
          style={[styles.fill, { width: `${((value - min) / (max - min)) * 100}%` }]}
        />
      </View>
      {isPosition && <Text>{formatTime(value)}</Text>}
      <Mixed slot={node.slot} />
      <Rejection slots={slots} slotKey={node.slot} />
    </View>
  );
}

const HEIGHT = 160;
// How far one swipe of a screen reader goes.
const STEPS = 20;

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
    <View style={[styles.stack, styles.row]}>
      <Text accessibilityRole="alert" style={styles.reason}>
        {t.why(slot.reason)}
      </Text>
      <Button onPress={() => retrySlot(slots, slotKey)} title={t.retry} />
      <Button onPress={() => slots.discard(slotKey)} title={t.discard} />
    </View>
  );
}

const styles = StyleSheet.create({
  stack: { gap: 8 },
  row: { flexDirection: "row", flexWrap: "wrap", alignItems: "center" },
  heard: { backgroundColor: "#d9f0e3" },
  toggle: {
    minHeight: 44,
    justifyContent: "center",
    paddingHorizontal: 12,
    backgroundColor: "#eee",
  },
  on: { backgroundColor: "#dde8f4" },
  short: {
    width: 28,
    height: 28,
    borderRadius: 14,
    overflow: "hidden",
    textAlign: "center",
    lineHeight: 28,
    backgroundColor: "#eee",
  },
  play: { width: 44, height: 44, alignItems: "center", justifyContent: "center" },
  reason: { flexShrink: 1, color: "crimson" },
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

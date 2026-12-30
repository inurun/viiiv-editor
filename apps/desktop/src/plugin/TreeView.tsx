import { PlayIcon } from "@phosphor-icons/react/dist/csr/Play";
import {
  formatTime,
  isPositionSlot,
  rowOfNode,
  useAudio,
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
import { createContext, use, useEffect, useRef, type PointerEvent, type ReactNode } from "react";

import { isComposing } from "../keys";
import { Button } from "../ui/Button";
import { TextField } from "../ui/Field";
import { initialOf } from "../ui/Initial";
import { Select, type Option } from "../ui/Select";
import { Switch } from "../ui/Switch";
import { Toggles } from "../ui/ToggleGroup";
import { Played, useIsHeard } from "./played";

type Props<Kind extends UiNode["kind"]> = {
  node: Extract<UiNode, { kind: Kind }>;
  slots: Slots;
};

// Tells that a name has to fit in a circle.
export const ShortNames = createContext(false);

// The slots of a tree that stands for several rows which do not agree, with the options that some of them have.
export const MixedSlots = createContext<ReadonlyMap<string, readonly string[]>>(new Map());

const Mixed = ({ slot }: { slot: string }) => {
  const t = useWords();
  return use(MixedSlots).has(slot) ? <span className="note">{t.plugin.mixed}</span> : null;
};

function Text({ text }: { text: string }) {
  const isShort = use(ShortNames);
  if (!isShort) return <p>{text}</p>;
  return (
    <p aria-label={text} role="img" title={text}>
      {initialOf(text)}
    </p>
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
      return <Text text={node.text} />;
    case "button":
      return <Button onClick={() => act(node.action)}>{node.label}</Button>;
    case "slider":
      return <Slider node={node} slots={slots} />;
    case "select":
      return <SelectSlot node={node} slots={slots} />;
    case "canvas":
      return <Bars node={node} slots={slots} />;
    case "audio":
      return <AudioButton act={act} node={node} play={play} />;
    case "switch":
      return <SwitchSlot node={node} slots={slots} />;
    case "toggle-group":
      return <ToggleSlot node={node} slots={slots} />;
    case "text-field":
      return <TextSlot key={node.slot} node={node} slots={slots} />;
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
  return <div className={`stack ${node.direction}`}>{children}</div>;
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
    <div
      aria-current={isHeard ? "true" : undefined}
      className={`stack ${node.direction}${isHeard ? " heard" : ""}`}
    >
      {children}
    </div>
  );
}

function SelectSlot({ node, slots }: Props<"select">) {
  const t = useWords();
  const slot = useSlot(slots, node.slot);
  const isMixed = use(MixedSlots).has(node.slot);
  return (
    <div>
      <Select
        label={t.choose}
        none={isMixed ? t.plugin.mixed : t.none}
        onChange={(value) => {
          slots.input(node.slot, value);
          void slots.commit(node.slot);
        }}
        options={node.options}
        value={slot ? (slot.value as string | null) : node.value}
      />
      <Rejection slots={slots} slotKey={node.slot} />
    </div>
  );
}

function SwitchSlot({ node, slots }: Props<"switch">) {
  const slot = useSlot(slots, node.slot);
  return (
    <div>
      <Switch
        isOn={slotValue<boolean>(slot, node.value)}
        label={node.label}
        onChange={(isOn) => {
          slots.input(node.slot, isOn);
          void slots.commit(node.slot);
        }}
      />
      <Mixed slot={node.slot} />
      <Rejection slots={slots} slotKey={node.slot} />
    </div>
  );
}

export const shorten = ({ value, label }: Option) => ({
  value,
  label: initialOf(label),
  title: label,
});

function ToggleSlot({ node, slots }: Props<"toggle-group">) {
  const slot = useSlot(slots, node.slot);
  const values = slotValue<readonly string[]>(slot, node.values, []);
  const isShort = use(ShortNames);
  // Only shown. What a person presses applies to all rows and starts from nothing.
  const used = use(MixedSlots).get(node.slot);
  const isMixed = used !== undefined && !slot;
  return (
    <div className={`inline${isMixed ? " mixed" : ""}`}>
      <span>{node.label}</span>
      <Toggles
        label={node.label}
        onPress={(value) => {
          slots.input(node.slot, toggled(node, values, value));
          void slots.commit(node.slot);
        }}
        options={isShort ? node.options.map(shorten) : node.options}
        values={isMixed ? used : values}
      />
      {!isShort && <Mixed slot={node.slot} />}
      <Rejection slots={slots} slotKey={node.slot} />
    </div>
  );
}

function TextSlot({ node, slots }: Props<"text-field">) {
  const { slot: key, label, placeholder } = node;
  const slot = useSlot(slots, key);
  // A field that goes away while it has the focus tells of no blur.
  useEffect(() => () => void slots.commit(key), [slots, key]);
  return (
    <div>
      <TextField
        label={label}
        onBlur={() => void slots.commit(key)}
        onKeyDown={(event) => {
          if (isComposing(event) || node.isMultiline) return;
          if (event.key === "Enter") void slots.commit(key);
        }}
        onValueChange={(value) => slots.input(key, value)}
        placeholder={placeholder}
        render={node.isMultiline ? <textarea rows={4} /> : undefined}
        value={slotValue<string>(slot, node.value)}
      />
      <Mixed slot={key} />
      <Rejection slots={slots} slotKey={key} />
    </div>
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
  return (
    <Button onClick={press}>
      <PlayIcon />
      {label}
    </Button>
  );
}

function Slider({ node, slots }: Props<"slider">) {
  const t = useWords();
  const slot = useSlot(slots, node.slot);
  const commit = () => void slots.commit(node.slot);
  const isPosition = isPositionSlot(node.slot);
  const value = slotValue(slot, node.value, node.fallback);
  // The plugin knows only of the times and not how long the sounds are.
  const length = use(Played)?.lengthMs ?? 0;
  return (
    <div className={isPosition ? "position" : undefined}>
      <input
        aria-label={isPosition ? t.plugin.position : t.plugin.value}
        aria-valuetext={isPosition ? formatTime(value) : undefined}
        max={isPosition ? Math.max(node.max, length, value) : node.max}
        min={node.min}
        onBlur={commit}
        onChange={(event) => slots.input(node.slot, Number(event.target.value))}
        onKeyUp={commit}
        onPointerUp={commit}
        step="0.01"
        type="range"
        value={value}
      />
      {isPosition && <span className="time">{formatTime(value)}</span>}
      <Mixed slot={node.slot} />
      <Rejection slots={slots} slotKey={node.slot} />
    </div>
  );
}

const WIDTH = 640;
const HEIGHT = 160;

function Bars({ node, slots }: Props<"canvas">) {
  const slot = useSlot(slots, node.slot);
  const canvas = useRef<HTMLCanvasElement>(null);
  const values = slotValue(slot, node.values, node.fallback);

  useEffect(() => {
    const context = canvas.current?.getContext("2d");
    if (!context) return;
    const width = WIDTH / values.length;
    context.clearRect(0, 0, WIDTH, HEIGHT);
    context.fillStyle = slot?.state === "rejected" ? "crimson" : "gray";
    values.forEach((value, at) => {
      const height = ((value - node.min) / (node.max - node.min)) * (HEIGHT - 16);
      context.fillRect(at * width + 1, HEIGHT - 16 - height, width - 2, height);
    });
    context.fillStyle = getComputedStyle(context.canvas).color;
    node.labels.forEach((label, at) => context.fillText(label, at * width + 2, HEIGHT - 4));
  }, [values, slot?.state, node]);

  function drag(event: PointerEvent<HTMLCanvasElement>) {
    if (!event.currentTarget.hasPointerCapture(event.pointerId)) return;
    const box = event.currentTarget.getBoundingClientRect();
    const current = slotValue(slots.get(node.slot), node.values, node.fallback);
    const at = barAt(event.clientX - box.left, box.width, current.length);
    const fraction = 1 - (event.clientY - box.top) / (box.height * (1 - 16 / HEIGHT));
    slots.input(node.slot, paint(current, at, valueAt(fraction, node.min, node.max)));
  }

  return (
    <div>
      <canvas
        height={HEIGHT}
        onLostPointerCapture={() => slots.commit(node.slot)}
        onPointerDown={(event) => {
          event.currentTarget.setPointerCapture(event.pointerId);
          drag(event);
        }}
        onPointerMove={drag}
        ref={canvas}
        width={WIDTH}
      />
      <Rejection slots={slots} slotKey={node.slot} />
    </div>
  );
}

export function Rejection({ slots, slotKey }: { slots: Slots; slotKey: string }) {
  const t = useWords();
  const slot = useSlot(slots, slotKey);
  if (slot?.state !== "rejected") return null;
  return (
    <span className="rejection" role="alert">
      {t.why(slot.reason)}
      <Button
        look="quiet"
        onClick={() => {
          slots.input(slotKey, slot.value);
          void slots.commit(slotKey);
        }}
      >
        {t.retry}
      </Button>
      <Button look="quiet" onClick={() => slots.discard(slotKey)}>
        {t.discard}
      </Button>
    </span>
  );
}

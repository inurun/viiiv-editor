import { PlayIcon } from "@phosphor-icons/react/dist/csr/Play";
import { useAudio, useSlot } from "@viiiv/client";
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
import { createContext, use, useEffect, useRef, type PointerEvent } from "react";

import { isComposing } from "../keys";
import { Button } from "../ui/Button";
import { TextField } from "../ui/Field";
import { Select, type Option } from "../ui/Select";
import { Switch } from "../ui/Switch";
import { Toggles } from "../ui/ToggleGroup";

type Props<Kind extends UiNode["kind"]> = {
  node: Extract<UiNode, { kind: Kind }>;
  slots: Slots;
};

// Tells that a name has to fit in a circle.
export const ShortNames = createContext(false);

// The slots of a tree that stands for several rows which do not agree, with the options that some of them have.
export const MixedSlots = createContext<ReadonlyMap<string, readonly string[]>>(new Map());

const Mixed = ({ slot }: { slot: string }) =>
  use(MixedSlots).has(slot) ? <span className="note">Mixed</span> : null;

// `Speaker A` and `Speaker B` differ in the last letter.
const initialOf = (name: string) => /\s(\S)$/.exec(name)?.[1] ?? Array.from(name)[0];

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
        <div className={`stack ${node.direction}`}>
          {tree.children.get(node.id)?.map((child) => (
            <TreeView act={act} key={child.id} node={child} play={play} slots={slots} tree={tree} />
          ))}
        </div>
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

function SelectSlot({ node, slots }: Props<"select">) {
  const slot = useSlot(slots, node.slot);
  const isMixed = use(MixedSlots).has(node.slot);
  return (
    <div>
      <Select
        label="Choose"
        none={isMixed ? "Mixed" : "None"}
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
  label: initialOf(label) ?? "",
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
  const slot = useSlot(slots, node.slot);
  const commit = () => void slots.commit(node.slot);
  return (
    <div>
      <input
        aria-label="Value"
        max={node.max}
        min={node.min}
        onBlur={commit}
        onChange={(event) => slots.input(node.slot, Number(event.target.value))}
        onKeyUp={commit}
        onPointerUp={commit}
        step="0.01"
        type="range"
        value={slotValue(slot, node.value, node.fallback)}
      />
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
  const slot = useSlot(slots, slotKey);
  if (slot?.state !== "rejected") return null;
  return (
    <span className="rejection" role="alert">
      {slot.reason}
      <Button
        look="quiet"
        onClick={() => {
          slots.input(slotKey, slot.value);
          void slots.commit(slotKey);
        }}
      >
        Retry
      </Button>
      <Button look="quiet" onClick={() => slots.discard(slotKey)}>
        Discard
      </Button>
    </span>
  );
}

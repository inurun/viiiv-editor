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
import { useEffect, useRef, type PointerEvent } from "react";

import { isComposing } from "./keys";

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
        <div className={`stack ${node.direction}`}>
          {tree.children.get(node.id)?.map((child) => (
            <TreeView act={act} key={child.id} node={child} play={play} slots={slots} tree={tree} />
          ))}
        </div>
      );
    case "text":
      return <p>{node.text}</p>;
    case "button":
      return (
        <button onClick={() => act(node.action)} type="button">
          {node.label}
        </button>
      );
    case "slider":
      return <Slider node={node} slots={slots} />;
    case "select":
      return <Select node={node} slots={slots} />;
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

function Select({ node, slots }: Props<"select">) {
  const slot = useSlot(slots, node.slot);
  return (
    <label>
      <select
        onChange={(event) => {
          slots.input(node.slot, event.target.value || null);
          void slots.commit(node.slot);
        }}
        value={(slot ? (slot.value as string | null) : node.value) ?? ""}
      >
        <option value="">（なし）</option>
        {node.options.map(({ value, label }) => (
          <option key={value} value={value}>
            {label}
          </option>
        ))}
      </select>
      <Rejection slots={slots} slotKey={node.slot} />
    </label>
  );
}

function Switch({ node, slots }: Props<"switch">) {
  const slot = useSlot(slots, node.slot);
  return (
    <label>
      <input
        checked={slotValue<boolean>(slot, node.value)}
        onChange={(event) => {
          slots.input(node.slot, event.target.checked);
          void slots.commit(node.slot);
        }}
        role="switch"
        type="checkbox"
      />
      {node.label}
      <Rejection slots={slots} slotKey={node.slot} />
    </label>
  );
}

function ToggleGroup({ node, slots }: Props<"toggle-group">) {
  const slot = useSlot(slots, node.slot);
  const values = slotValue<readonly string[]>(slot, node.values, []);
  return (
    <div aria-label={node.label} role="group">
      {node.label}
      {node.options.map(({ value, label }) => (
        <button
          aria-pressed={values.includes(value)}
          key={value}
          onClick={() => {
            slots.input(node.slot, toggled(node, values, value));
            void slots.commit(node.slot);
          }}
          type="button"
        >
          {label}
        </button>
      ))}
      <Rejection slots={slots} slotKey={node.slot} />
    </div>
  );
}

function TextField({ node, slots }: Props<"text-field">) {
  const { slot: key, label, placeholder } = node;
  const slot = useSlot(slots, key);
  // A field that goes away while it has the focus tells of no blur.
  useEffect(() => () => void slots.commit(key), [slots, key]);
  const field = {
    onBlur: () => void slots.commit(key),
    onChange: ({ target }: { target: { value: string } }) => slots.input(key, target.value),
    placeholder,
    value: slotValue<string>(slot, node.value),
  };
  return (
    <label className="field">
      {label}
      {node.isMultiline ? (
        <textarea {...field} rows={4} />
      ) : (
        <input
          {...field}
          onKeyDown={(event) => {
            if (isComposing(event)) return;
            if (event.key === "Enter") void slots.commit(key);
          }}
        />
      )}
      <Rejection slots={slots} slotKey={key} />
    </label>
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
    <button onClick={press} type="button">
      {label}
    </button>
  );
}

function Slider({ node, slots }: Props<"slider">) {
  const slot = useSlot(slots, node.slot);
  const commit = () => void slots.commit(node.slot);
  return (
    <label>
      <input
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
      <Rejection slots={slots} slotKey={node.slot} />
    </label>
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
    context.fillStyle = slot?.state === "rejected" ? "crimson" : "steelblue";
    values.forEach((value, at) => {
      const height = ((value - node.min) / (node.max - node.min)) * (HEIGHT - 16);
      context.fillRect(at * width + 1, HEIGHT - 16 - height, width - 2, height);
    });
    context.fillStyle = "gray";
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

function Rejection({ slots, slotKey }: { slots: Slots; slotKey: string }) {
  const slot = useSlot(slots, slotKey);
  if (slot?.state !== "rejected") return null;
  return (
    <button onClick={() => slots.discard(slotKey)} type="button">
      {slot.reason}（破棄）
    </button>
  );
}

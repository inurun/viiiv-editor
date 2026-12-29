import type { UiNode } from "./tree.ts";

const MAX_MORAS = 32;

export type AccentLine = {
  id: number;
  text: string;
  pitch?: readonly number[];
  speed?: number;
};

const moras = (text: string) => Array.from(text).slice(0, MAX_MORAS);

function defaultPitch(text: string) {
  return moras(text).map((mora) => 0.2 + ((mora.codePointAt(0) ?? 0) % 7) / 10);
}

export function accentTree({ id, text, pitch, speed }: AccentLine): UiNode[] {
  const labels = moras(text);
  const fallback = defaultPitch(text);
  const values = fallback.map((value, at) => pitch?.[at] ?? value);
  const bars: UiNode = {
    id: "pitch",
    parent: "root",
    kind: "canvas",
    slot: `pitch:${id}`,
    values,
    fallback,
    labels,
    min: 0,
    max: 1,
  };
  return [
    { id: "root", parent: null, kind: "stack", direction: "column" },
    { id: "text", parent: "root", kind: "text", text },
    ...(labels.length > 0 ? [bars] : []),
    { id: "controls", parent: "root", kind: "stack", direction: "row" },
    {
      id: "speed",
      parent: "controls",
      kind: "slider",
      slot: `speed:${id}`,
      value: speed ?? 1,
      fallback: 1,
      min: 0.5,
      max: 2,
    },
    { id: "reset", parent: "controls", kind: "button", label: "Reset", action: "reset" },
  ];
}

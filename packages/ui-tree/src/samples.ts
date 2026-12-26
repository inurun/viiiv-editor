import type { UiNode } from "./tree.ts";

const MAX_MORAS = 32;

export type AccentLine = {
  id: number;
  text: string;
  pitch?: readonly number[];
  speed?: number;
};

const moras = (text: string) => Array.from(text).slice(0, MAX_MORAS);

export function defaultPitch(text: string) {
  return moras(text).map((mora) => 0.2 + ((mora.codePointAt(0) ?? 0) % 7) / 10);
}

export function accentTree({ id, text, pitch, speed = 1 }: AccentLine): UiNode[] {
  const labels = moras(text);
  const defaults = defaultPitch(text);
  const values = labels.map((_, at) => pitch?.[at] ?? defaults[at]!);
  return [
    { id: "root", parent: null, kind: "stack", direction: "column" },
    { id: "text", parent: "root", kind: "text", text },
    {
      id: "pitch",
      parent: "root",
      kind: "canvas",
      slot: `pitch:${id}`,
      values,
      labels,
      min: 0,
      max: 1,
    },
    { id: "controls", parent: "root", kind: "stack", direction: "row" },
    {
      id: "speed",
      parent: "controls",
      kind: "slider",
      slot: `speed:${id}`,
      value: speed,
      min: 0.5,
      max: 2,
    },
    { id: "reset", parent: "controls", kind: "button", label: "リセット", action: "reset" },
  ];
}

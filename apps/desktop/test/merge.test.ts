import type { UiNode } from "@viiiv/ui-tree";
import { expect, test } from "vitest";

import { formatDay } from "../src/day";
import { mergeTrees } from "../src/plugin/merge";

const root: UiNode = { id: "root", parent: null, kind: "stack", direction: "row" };
const options = ["a", "b", "c"].map((value) => ({ value, label: value }));
const tree = (speaker: string, speed: number, extra: UiNode[] = []): UiNode[] => [
  root,
  {
    id: "speaker",
    parent: "root",
    kind: "toggle-group",
    slot: "speaker",
    label: "Speaker",
    values: [speaker],
    options,
    isMultiple: false,
  },
  {
    id: "speed",
    parent: "root",
    kind: "slider",
    slot: "speed",
    value: speed,
    fallback: 1,
    min: 0,
    max: 2,
  },
  ...extra,
];

test("rows that agree are shown as one, and what differs is told", () => {
  const same = mergeTrees([tree("a", 0.5), tree("a", 0.5)])!;
  expect(same.mixed.size).toBe(0);
  expect(same.nodes).toEqual(tree("a", 0.5));
  const { nodes, mixed } = mergeTrees([tree("c", 0.5), tree("a", 2), tree("a", 2)])!;
  expect([...mixed]).toEqual([
    ["speaker", ["a", "c"]],
    ["speed", []],
  ]);
  expect(nodes).toMatchObject([{}, { values: [], isMultiple: false }, { value: 1 }]);
});

test("what only some rows have, and what acts on one, is left out", () => {
  const button: UiNode = { id: "b", parent: "root", kind: "button", label: "Reset", action: "r" };
  const isOn: UiNode = {
    id: "on",
    parent: "root",
    kind: "switch",
    slot: "on",
    label: "On",
    value: true,
  };
  const merged = mergeTrees([tree("a", 1, [button, isOn]), tree("a", 1, [button])])!;
  expect(merged.nodes.map(({ id }) => id)).toEqual(["root", "speaker", "speed"]);
  expect(mergeTrees([[root, button], tree("a", 1)])).toBeNull();
  expect(mergeTrees([])).toBeNull();
});

test("a day is told with its year only if that is another one", () => {
  const now = new Date(2026, 11, 29, 9);
  expect(formatDay(new Date(2026, 11, 29, 1).getTime(), now)).toBe("Today");
  expect(formatDay(new Date(2026, 11, 28, 23).getTime(), now)).toBe("Dec 28");
  expect(formatDay(new Date(2025, 11, 29).getTime(), now)).toBe("Dec 29, 2025");
});

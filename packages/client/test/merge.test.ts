import assert from "node:assert/strict";
import { test } from "node:test";

import type { UiNode } from "@viiiv/ui-tree";

import { mergeTrees } from "../src/merge.ts";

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
  assert.equal(same.mixed.size, 0);
  assert.deepEqual(same.nodes, tree("a", 0.5));
  const { nodes, mixed } = mergeTrees([tree("c", 0.5), tree("a", 2), tree("a", 2)])!;
  assert.deepEqual(
    [...mixed],
    [
      ["speaker", ["a", "c"]],
      ["speed", []],
    ],
  );
  assert.partialDeepStrictEqual(nodes, [{}, { values: [], isMultiple: false }, { value: 1 }]);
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
  assert.deepEqual(
    merged.nodes.map(({ id }) => id),
    ["root", "speaker", "speed"],
  );
  assert.equal(mergeTrees([[root, button], tree("a", 1)]), null);
  assert.equal(mergeTrees([]), null);
});

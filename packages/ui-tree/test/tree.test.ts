import assert from "node:assert/strict";
import { test } from "node:test";

import { accentTree, buildTree, type UiNode } from "../src/index.ts";

const stack = (id: string, parent: string | null): UiNode => ({
  id,
  parent,
  kind: "stack",
  direction: "column",
});
const text = (id: string, parent: string | null): UiNode => ({
  id,
  parent,
  kind: "text",
  text: id,
});

const flawOf = (nodes: UiNode[], flaw: string) => assert.throws(() => buildTree(nodes), { flaw });

test("keeps children in node order", () => {
  const tree = buildTree([text("b", "a"), stack("a", null), text("c", "a")]);
  assert.equal(tree.root.id, "a");
  assert.deepEqual(
    tree.children.get("a")?.map((node) => node.id),
    ["b", "c"],
  );
});

test("rejects broken trees", () => {
  flawOf([stack("a", null), stack("a", "a")], "duplicate");
  flawOf([], "root");
  flawOf([stack("a", null), stack("b", null)], "root");
  flawOf([stack("a", null), text("b", "missing")], "orphan");
  flawOf([stack("a", null), text("b", "a"), text("c", "b")], "leaf-parent");
  flawOf([stack("a", null), stack("b", "c"), stack("c", "b")], "cycle");
  flawOf([stack("a", null), stack("b", "b")], "cycle");
});

const slider = (id: string, slot: string, max = 1): UiNode => ({
  id,
  parent: "a",
  kind: "slider",
  slot,
  value: 0,
  fallback: 0,
  min: 0,
  max,
});

test("rejects broken controls", () => {
  flawOf([stack("a", null), slider("b", "s"), slider("c", "s")], "slot");
  flawOf([stack("a", null), slider("b", "s", 0)], "range");
  const canvas: UiNode = {
    id: "b",
    parent: "a",
    kind: "canvas",
    slot: "s",
    values: [0],
    fallback: [0],
    labels: [],
    min: 0,
    max: 1,
  };
  flawOf([stack("a", null), canvas], "length");
});

test("an empty line has no bars", () => {
  assert.equal(buildTree(accentTree({ id: 1, text: "" })).ui, "declarative");
});

test("a canvas makes the UI custom", () => {
  assert.equal(buildTree([stack("a", null), text("b", "a")]).ui, "declarative");
  assert.equal(buildTree(accentTree({ id: 1, text: "こんにちは" })).ui, "custom");
});

test("accent values follow the text and keep given pitch", () => {
  const nodes = accentTree({ id: 7, text: "あい", pitch: [0.9] });
  const canvas = nodes.find((node) => node.kind === "canvas");
  assert.equal(canvas?.slot, "pitch:7");
  assert.equal(canvas?.values.length, 2);
  assert.equal(canvas?.values[0], 0.9);
});

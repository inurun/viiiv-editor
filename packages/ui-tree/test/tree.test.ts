import assert from "node:assert/strict";
import { test } from "node:test";

import { accentTree, buildTree, type UiNode } from "../src/index.ts";
import trees from "./trees.json" with { type: "json" };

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

test("keeps children in node order", () => {
  const tree = buildTree([text("b", "a"), stack("a", null), text("c", "a")]);
  assert.equal(tree.root.id, "a");
  assert.deepEqual(
    tree.children.get("a")?.map((node) => node.id),
    ["b", "c"],
  );
});

test("agrees with the Host on every shared tree", () => {
  for (const { name, nodes, flaw } of trees as {
    name: string;
    nodes: UiNode[];
    flaw: string | null;
  }[]) {
    if (flaw) assert.throws(() => buildTree(nodes), { flaw }, name);
    else buildTree(nodes);
  }
});

test("rejects too many nodes", () => {
  const nodes = [stack("root", null)];
  while (nodes.length < 1_000) nodes.push(text(`${nodes.length}`, "root"));
  buildTree(nodes);
  assert.throws(() => buildTree([...nodes, text("extra", "root")]), { flaw: "size" });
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

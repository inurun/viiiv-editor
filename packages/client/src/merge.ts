import type { SlotValue, UiNode } from "@viiiv/ui-tree";

type Control = Extract<UiNode, { slot: string }>;

const valueOf = (node: Control): SlotValue => ("values" in node ? node.values : node.value);
const isEqual = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);

// One tree for several rows: what all of them have, and which slots differ, with the options that some rows have.
// Null if they share no slot.
// What acts on one row, such as a button or the reading of its text, is left out.
export function mergeTrees(trees: readonly (readonly UiNode[])[]) {
  const [first, ...others] = trees;
  if (!first) return null;
  const mixed = new Map<string, readonly string[]>();
  const known = others.map((nodes) => new Map(nodes.map((node) => [node.id, node])));

  const nodes = first.flatMap((node): UiNode[] => {
    const same = known.map((byId) => byId.get(node.id));
    if (node.kind === "stack") return [node];
    if (node.kind === "text") return same.every((other) => isEqual(other, node)) ? [node] : [];
    if (!("slot" in node) || node.kind === "canvas") return [];
    const controls = same.filter(
      (other): other is Control =>
        other !== undefined &&
        "slot" in other &&
        other.kind === node.kind &&
        other.slot === node.slot,
    );
    if (controls.length < same.length) return [];
    if (controls.every((other) => isEqual(valueOf(other), valueOf(node)))) return [node];
    mixed.set(node.slot, []);
    switch (node.kind) {
      case "toggle-group": {
        const used = new Set([node, ...controls].flatMap((it) => valueOf(it) as string[]));
        const values = node.options.flatMap(({ value }) => (used.has(value) ? [value] : []));
        // They may be more than one row can have, so they are not the values of the group.
        mixed.set(node.slot, values);
        return [{ ...node, values: [] }];
      }
      case "select":
        return [{ ...node, value: null }];
      case "switch":
        return [{ ...node, value: false }];
      case "slider":
        return [{ ...node, value: node.fallback }];
      case "text-field":
        return [{ ...node, value: "" }];
    }
  });
  return nodes.some((node) => "slot" in node) ? { nodes, mixed } : null;
}

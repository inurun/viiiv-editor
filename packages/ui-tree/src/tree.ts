const MAX_NODES = 1_000;
const MAX_DEPTH = 16;
const MAX_ITEMS = 2_000;

type Range = { min: number; max: number };

type Choice<T = string> = { value: string; label: T };

/** `T` is what a person reads: a string, or whatever holds it in several languages. */
export type UiNode<T = string> = { id: string; parent: string | null } & (
  | { kind: "stack"; direction: "row" | "column" }
  | { kind: "text"; text: T }
  | { kind: "button"; label: T; action: string }
  | ({ kind: "slider"; slot: string; value: number; fallback: number } & Range)
  | ({
      kind: "canvas";
      slot: string;
      values: number[];
      fallback: number[];
      labels: string[];
    } & Range)
  | { kind: "select"; slot: string; value: string | null; options: Choice<T>[] }
  | { kind: "audio"; label: T; artifact: string; action: string; isReady: boolean }
  | { kind: "switch"; slot: string; label: T; value: boolean }
  | {
      kind: "toggle-group";
      slot: string;
      label: T;
      values: string[];
      options: Choice<T>[];
      isMultiple: boolean;
    }
  | {
      kind: "text-field";
      slot: string;
      label: T;
      value: T;
      placeholder: T;
      isMultiline: boolean;
    }
);

export type UiTree = {
  root: UiNode;
  children: ReadonlyMap<string, readonly UiNode[]>;
  ui: "declarative" | "custom";
};

type Flaw =
  | "size"
  | "depth"
  | "duplicate"
  | "root"
  | "orphan"
  | "leaf-parent"
  | "cycle"
  | "slot"
  | "range"
  | "length"
  | "choice"
  | "items";

export class UiTreeError extends Error {
  readonly flaw: Flaw;

  constructor(flaw: Flaw, id: string) {
    super(`${flaw}: ${id}`);
    this.flaw = flaw;
  }
}

/** Every option may be chosen once. */
function areValidChoices(options: readonly Choice[], chosen: readonly string[]) {
  const left = new Set(options.map((option) => option.value));
  if (left.size !== options.length || left.has("")) return false;
  return chosen.every((value) => left.delete(value));
}

export function buildTree(nodes: readonly UiNode[]): UiTree {
  const extraNode = nodes[MAX_NODES];
  if (extraNode) throw new UiTreeError("size", extraNode.id);

  const byId = new Map<string, UiNode>();
  const slots = new Set<string>();
  let items = 0;
  for (const node of nodes) {
    if (byId.has(node.id)) throw new UiTreeError("duplicate", node.id);
    byId.set(node.id, node);
    if (!("slot" in node)) continue;
    if (node.kind === "select" || node.kind === "toggle-group") items += node.options.length;
    if (node.kind === "canvas") items += Math.max(node.labels.length, node.values.length);
    if (items > MAX_ITEMS) throw new UiTreeError("items", node.id);
    if (slots.has(node.slot)) throw new UiTreeError("slot", node.id);
    slots.add(node.slot);
    if (node.kind === "select") {
      const chosen = node.value === null ? [] : [node.value];
      if (!areValidChoices(node.options, chosen)) throw new UiTreeError("choice", node.id);
      continue;
    }
    if (node.kind === "toggle-group") {
      const isTooMany = !node.isMultiple && node.values.length > 1;
      if (isTooMany || !areValidChoices(node.options, node.values)) {
        throw new UiTreeError("choice", node.id);
      }
      continue;
    }
    if (node.kind === "switch" || node.kind === "text-field") continue;
    if (!(node.min < node.max)) throw new UiTreeError("range", node.id);
    if (node.kind !== "canvas") continue;
    const { values, fallback, labels } = node;
    if (values.length !== labels.length || fallback.length !== labels.length) {
      throw new UiTreeError("length", node.id);
    }
  }

  const roots: UiNode[] = [];
  const children = new Map<string, UiNode[]>();
  for (const node of nodes) {
    if (node.parent === null) {
      roots.push(node);
      continue;
    }
    const parent = byId.get(node.parent);
    if (!parent) throw new UiTreeError("orphan", node.id);
    if (parent.kind !== "stack") throw new UiTreeError("leaf-parent", node.id);
    const siblings = children.get(parent.id);
    if (siblings) siblings.push(node);
    else children.set(parent.id, [node]);
  }

  const [root, extra] = roots;
  if (!root || extra) throw new UiTreeError("root", extra?.id ?? "missing");

  const depths = new Map([[root.id, 1]]);
  for (const [id, depth] of depths) {
    for (const child of children.get(id) ?? []) depths.set(child.id, depth + 1);
  }
  const unreached = nodes.find((node) => !depths.has(node.id));
  if (unreached) throw new UiTreeError("cycle", unreached.id);
  const deep = nodes.find((node) => (depths.get(node.id) ?? 0) > MAX_DEPTH);
  if (deep) throw new UiTreeError("depth", deep.id);

  const ui = nodes.some((node) => node.kind === "canvas") ? "custom" : "declarative";
  return { root, children, ui };
}

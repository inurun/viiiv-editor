const MAX_NODES = 1_000;
const MAX_DEPTH = 16;

type Range = { min: number; max: number };

export type UiNode = { id: string; parent: string | null } & (
  | { kind: "stack"; direction: "row" | "column" }
  | { kind: "text"; text: string }
  | { kind: "button"; label: string; action: string }
  | ({ kind: "slider"; slot: string; value: number; fallback: number } & Range)
  | ({
      kind: "canvas";
      slot: string;
      values: number[];
      fallback: number[];
      labels: string[];
    } & Range)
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
  | "length";

export class UiTreeError extends Error {
  readonly flaw: Flaw;

  constructor(flaw: Flaw, id: string) {
    super(`${flaw}: ${id}`);
    this.flaw = flaw;
  }
}

export function buildTree(nodes: readonly UiNode[]): UiTree {
  const extraNode = nodes[MAX_NODES];
  if (extraNode) throw new UiTreeError("size", extraNode.id);

  const byId = new Map<string, UiNode>();
  const slots = new Set<string>();
  for (const node of nodes) {
    if (byId.has(node.id)) throw new UiTreeError("duplicate", node.id);
    byId.set(node.id, node);
    if (node.kind !== "slider" && node.kind !== "canvas") continue;
    if (slots.has(node.slot)) throw new UiTreeError("slot", node.id);
    slots.add(node.slot);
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

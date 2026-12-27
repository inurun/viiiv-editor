import type { Kind, Row } from "./ipc";

const MAX_WINDOW = 1_000;
const MAX_MATCHES = 100;
const DEMO = /^demo:(\d+)$/;
const SAMPLE: [Kind, string][] = [
  ["section", "はじめに"],
  ["line", "こんにちは"],
  ["line", "今日はいい天気ですね"],
  ["line", "それでは始めましょう"],
];

// Applies one change and returns the change that reverts it.
type Step = () => Step;

type Script = { rows: Row[]; nextId: number; undo: Step[]; redo: Step[] };

type Args = {
  dir: string;
  start: number;
  count: number;
  id: number;
  after: number | null;
  kind: Kind;
  text: string;
  query: string;
  ns: "pitch" | "speed";
  value: unknown;
};

const scripts = new Map<string, Script>();
let opened: Script | undefined;

const newRow = (id: number, kind: Kind, text: string): Row => ({
  id,
  kind,
  text,
  pitch: null,
  speed: null,
});

function create(dir: string): Script {
  const demo = DEMO.exec(dir);
  const seeds: [Kind, string][] = demo
    ? Array.from({ length: Number(demo[1]) }, (_, at) => ["line", `台詞 ${at + 1}`])
    : dir === ""
      ? SAMPLE
      : [];
  const rows = seeds.map(([kind, text], at) => newRow(at + 1, kind, text));
  return { rows, nextId: rows.length + 1, undo: [], redo: [] };
}

function position({ rows }: Script, id: number) {
  const at = rows.findIndex((row) => row.id === id);
  if (at < 0) throw new Error(`row ${id} does not exist`);
  return at;
}

const insert =
  (script: Script, at: number, row: Row): Step =>
  () => {
    script.rows.splice(at, 0, row);
    return remove(script, at);
  };

const remove =
  (script: Script, at: number): Step =>
  () => {
    const [row] = script.rows.splice(at, 1);
    return insert(script, at, row!);
  };

const replace =
  (script: Script, at: number, next: Row): Step =>
  () => {
    const previous = script.rows[at]!;
    script.rows[at] = next;
    return replace(script, at, previous);
  };

function edit(script: Script, step: Step) {
  script.undo.push(step());
  script.redo = [];
}

function patch(script: Script, id: number, fields: Partial<Row>) {
  const at = position(script, id);
  edit(script, replace(script, at, { ...script.rows[at]!, ...fields }));
}

function replay(from: Step[], to: Step[]) {
  const step = from.pop();
  if (step) to.push(step());
}

function run(command: string, args: Args): unknown {
  if (command === "open_script") {
    opened = scripts.get(args.dir) ?? create(args.dir);
    scripts.set(args.dir, opened);
    return;
  }
  const script = opened;
  if (!script) throw new Error("no script is open");
  const { rows } = script;
  switch (command) {
    case "window": {
      const start = Math.min(args.start, rows.length);
      const end = start + Math.min(args.count, MAX_WINDOW);
      return { start, total: rows.length, rows: rows.slice(start, end) };
    }
    case "row":
      return rows.find((row) => row.id === args.id) ?? null;
    case "search":
      return rows
        .flatMap(({ id, text }, index) => (text.includes(args.query) ? [{ index, id, text }] : []))
        .slice(0, MAX_MATCHES);
    case "insert_row": {
      const at = args.after === null ? rows.length : position(script, args.after) + 1;
      const id = script.nextId++;
      edit(script, insert(script, at, newRow(id, args.kind, args.text)));
      return id;
    }
    case "delete_row":
      return edit(script, remove(script, position(script, args.id)));
    case "set_text":
      return patch(script, args.id, { text: args.text });
    case "set_ext":
      return patch(script, args.id, { [args.ns]: args.value });
    case "unset_ext":
      return patch(script, args.id, { [args.ns]: null });
    case "undo":
      return replay(script.undo, script.redo);
    case "redo":
      return replay(script.redo, script.undo);
    case "flush":
      return;
    default:
      throw new Error(`unknown command: ${command}`);
  }
}

export async function invoke(command: string, args?: Record<string, unknown>) {
  return run(command, args as Args);
}

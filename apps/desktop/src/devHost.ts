import type { Kind, Row } from "@viiiv/client";

import { runAccount } from "./devAccount";
import { panel, run as runPlugin, send } from "./devPanel";
import type { DevRow } from "./devPlugins";
import { runRemote } from "./devRemote";

const MAX_WINDOW = 1_000;
const MAX_MATCHES = 100;
const DEMO = /^demo:(\d+)$/;
const SAMPLE: [Kind, string][] = [
  ["section", "はじめに"],
  ["line", "こんにちは"],
  ["line", "今日はいい天気ですね"],
  ["line", "それでは始めましょう"],
];

const SCRIPT_COMMANDS = new Set([
  "window",
  "panel",
  "plugin_action",
  "plugin_slot",
  "search",
  "insert_row",
  "delete_row",
  "set_text",
  "undo",
  "redo",
  "flush",
  "artifact",
]);

type Step = () => Step;

type Script = { ver: number; rows: DevRow[]; nextId: number; undo: Step[]; redo: Step[] };

type Args = {
  dir: string;
  start: number;
  count: number;
  id: number;
  after: number | null;
  kind: Kind;
  text: string;
  query: string;
  row: number;
};

const scripts = new Map<string, Script>();
let opened: Script | undefined;

const newRow = (id: number, kind: Kind, text: string): DevRow => ({
  id,
  kind,
  text,
  ext: {},
});

function create(dir: string): Script {
  const demo = DEMO.exec(dir);
  const seeds: [Kind, string][] = demo
    ? Array.from({ length: Number(demo[1]) }, (_, at) => ["line", `台詞 ${at + 1}`])
    : dir === ""
      ? SAMPLE
      : [];
  const rows = seeds.map(([kind, text], at) => newRow(at + 1, kind, text));
  return { ver: 0, rows, nextId: rows.length + 1, undo: [], redo: [] };
}

function position({ rows }: Script, id: number) {
  const at = rows.findIndex((row) => row.id === id);
  if (at < 0) throw `row ${id} does not exist`;
  return at;
}

const insert =
  (script: Script, at: number, row: DevRow): Step =>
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
  (script: Script, at: number, next: DevRow): Step =>
  () => {
    const previous = script.rows[at]!;
    script.rows[at] = next;
    return replace(script, at, previous);
  };

function edit(script: Script, step: Step) {
  script.ver++;
  script.undo.push(step());
  script.redo = [];
}

function patch(script: Script, id: number, fields: Partial<DevRow>) {
  const at = position(script, id);
  edit(script, replace(script, at, { ...script.rows[at]!, ...fields }));
}

function replay(script: Script, from: Step[], to: Step[]) {
  const step = from.pop();
  if (!step) return;
  script.ver++;
  to.push(step());
}

function run(command: string, args: Args): unknown {
  if (command === "open_script") {
    opened = scripts.get(args.dir) ?? create(args.dir);
    opened.undo = [];
    opened.redo = [];
    scripts.set(args.dir, opened);
    return;
  }
  const script = opened;
  if (!script) {
    if (SCRIPT_COMMANDS.has(command)) throw "no script is open";
    return runPlugin(command, args as never);
  }
  const { rows } = script;
  switch (command) {
    case "window": {
      const start = Math.min(args.start, rows.length);
      const end = start + Math.min(args.count, MAX_WINDOW);
      const window = rows.slice(start, end).map(({ id, kind, text }): Row => ({ id, kind, text }));
      return { ver: script.ver, start, total: rows.length, rows: window };
    }
    case "panel": {
      const row = rows.find(({ id }) => id === args.row);
      return row ? panel(row, script.ver) : null;
    }
    case "plugin_action":
    case "plugin_slot": {
      const get = () => rows.find(({ id }) => id === args.row);
      return send(command, args as never, {
        get,
        set(plugin, value) {
          const { ext } = script.rows[position(script, args.row)]!;
          patch(script, args.row, { ext: { ...ext, [plugin]: value } });
        },
      });
    }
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
    case "undo":
      return replay(script, script.undo, script.redo);
    case "redo":
      return replay(script, script.redo, script.undo);
    case "flush":
      return;
    default:
      return runPlugin(command, args as never);
  }
}

export async function invoke(command: string, args?: Record<string, unknown>) {
  return runAccount(command, args) ?? runRemote(command, args) ?? run(command, args as Args);
}

import type { Kind, Person, Row, SurfaceView } from "@viiiv/client";

import { runAccount } from "./devAccount";
import { runJoined } from "./devJoined";
import { panel, run as runPlugin, send } from "./devPanel";
import type { DevRow } from "./devPlugins";
import { projectOf, runProjects } from "./devProjects";
import { runRemote } from "./devRemote";
import type { News } from "./ipc";

const MAX_WINDOW = 1_000;
const MAX_MATCHES = 100;
const DEMO = /^demo-(\d+)$/;
const SAMPLE: [Kind, string][] = [
  ["section", "はじめに"],
  ["line", "こんにちは"],
  ["line", "今日はいい天気ですね"],
  ["line", "それでは始めましょう"],
];

type Step = () => Step;

type Script = {
  ver: number;
  // The row 0, which holds what plugins keep for the Script.
  settings: DevRow;
  rows: DevRow[];
  nextId: number;
  undo: Step[];
  redo: Step[];
};

type Args = {
  script: string;
  changed: (news: News) => void;
  start: number;
  count: number;
  id: number;
  after: number | null;
  kind: Kind;
  text: string;
  query: string;
  view: SurfaceView;
};

const scripts = new Map<string, Script>();
// Somebody else is always at the second row of the first Script.
const COLLEAGUE: Person = { id: 1, name: "開発用の端末 1", role: "guest", row: 2 };

const newRow = (id: number, kind: Kind, text: string): DevRow => ({
  id,
  kind,
  text,
  ext: {},
});

function create(name: string, isSample: boolean): Script {
  const demo = DEMO.exec(name);
  const seeds: [Kind, string][] = demo
    ? Array.from({ length: Number(demo[1]) }, (_, at) => ["line", `台詞 ${at + 1}`])
    : isSample
      ? SAMPLE
      : [];
  const rows = seeds.map(([kind, text], at) => newRow(at + 1, kind, text));
  const settings = newRow(0, "line", "");
  return { ver: 0, settings, rows, nextId: rows.length + 1, undo: [], redo: [] };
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

const replaceSettings =
  (script: Script, next: DevRow): Step =>
  () => {
    const previous = script.settings;
    script.settings = next;
    return replaceSettings(script, previous);
  };

const subject = ({ settings, rows }: Script, { surface, row }: SurfaceView) =>
  surface === "inspector" ? rows.find(({ id }) => id === row) : settings;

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
  if (args?.script === undefined) return runPlugin(command, args as never);
  const { id: project, isDefault, scripts: names } = projectOf();
  if (!names.includes(args.script)) throw "the Script does not exist";
  const isSample = isDefault && args.script === "default";
  const key = `${project}/${args.script}`;
  const script = scripts.get(key) ?? create(args.script, isSample);
  scripts.set(key, script);
  const { rows } = script;
  switch (command) {
    case "open_script":
      return runPlugin("watch", { changed: () => args.changed("content") } as never);
    case "people":
      return isSample ? [COLLEAGUE] : [];
    case "select_row":
      return;
    case "window": {
      const start = Math.min(args.start, rows.length);
      const end = start + Math.min(args.count, MAX_WINDOW);
      const window = rows.slice(start, end).map(({ id, kind, text, time }): Row => ({
        id,
        kind,
        text,
        ...(time && { time }),
      }));
      return { ver: script.ver, start, total: rows.length, rows: window };
    }
    case "panel": {
      const { view } = args;
      const isGone = view.row !== null && !rows.some(({ id }) => id === view.row);
      const row = subject(script, view);
      return row && !isGone ? panel(view, row, rows, script.ver) : null;
    }
    case "plugin_action":
    case "plugin_slot": {
      const get = () => subject(script, args.view);
      return send(command, args as never, {
        get,
        rows: () => rows,
        set(plugin, value) {
          const row = get()!;
          const ext = { ...row.ext, [plugin]: value };
          if (row.id === 0) edit(script, replaceSettings(script, { ...row, ext }));
          else patch(script, row.id, { ext });
        },
        setTime: (row, time) => patch(script, row, { time }),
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
  return (
    runAccount(command, args) ??
    runProjects(command, args) ??
    runJoined(command, args) ??
    runRemote(command, args) ??
    run(command, args as Args)
  );
}

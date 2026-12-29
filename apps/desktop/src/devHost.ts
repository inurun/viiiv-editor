import {
  isEmptyView,
  type Kind,
  type Person,
  type Row,
  type SurfaceView,
  type Time,
} from "@viiiv/client";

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
  ids: number[];
  held: number[];
  after: number | null;
  kind: Kind;
  text: string;
  texts: string[];
  time: Time;
  query: string;
  replacement: string;
  view: SurfaceView;
  views: SurfaceView[];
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
  (script: Script, at: number, rows: DevRow[]): Step =>
  () => {
    script.rows.splice(at, 0, ...rows);
    return remove(script, at, rows.length);
  };

const remove =
  (script: Script, at: number, count = 1): Step =>
  () =>
    insert(script, at, script.rows.splice(at, count));

const all =
  (steps: Step[]): Step =>
  () => {
    const undone = steps.map((step) => step());
    undone.reverse();
    return all(undone);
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

const isAboutRow = (view: SurfaceView) =>
  isEmptyView({ ...view, row: null }) || (view.surface === "modal" && view.row !== null);

const subject = ({ settings, rows }: Script, view: SurfaceView) =>
  isAboutRow(view) ? rows.find(({ id }) => id === view.row) : settings;

function find(script: Script, isWanted: (row: DevRow) => boolean) {
  const matches = script.rows.flatMap((row, index) =>
    isWanted(row) ? [{ index, id: row.id, text: row.text }] : [],
  );
  return matches.slice(0, MAX_MATCHES);
}

function show(script: Script, view: SurfaceView) {
  const { rows, ver } = script;
  const isGone = view.row !== null && !rows.some(({ id }) => id === view.row);
  const row = subject(script, view);
  return row && !isGone ? panel(view, row, rows, script.settings.ext, ver) : null;
}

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
      const known = new Set(args.held.length > 0 ? rows.map(({ id }) => id) : []);
      const gone = args.held.filter((id) => !known.has(id));
      return { ver: script.ver, start, total: rows.length, rows: window, gone };
    }
    case "panels":
      return args.views.map((view) => show(script, view));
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
        setSettings: (ext) => edit(script, replaceSettings(script, { ...script.settings, ext })),
        settings: () => script.settings.ext,
        setTime: (row, time) => patch(script, row, { time }),
        insert(texts) {
          const added = texts.map((text) => newRow(script.nextId++, "line", text));
          edit(script, insert(script, rows.length, added));
        },
      });
    }
    case "search":
      return find(script, ({ text }) => text.includes(args.query));
    case "outline":
      return find(script, ({ kind }) => kind === "section");
    case "replace_text": {
      if (args.query === "") throw "nothing to search for";
      const steps = rows.flatMap((row, at) => {
        const text = row.text.replaceAll(args.query, args.replacement);
        return text === row.text ? [] : [replace(script, at, { ...row, text })];
      });
      if (steps.length > 0) edit(script, all(steps));
      return steps.length;
    }
    case "insert_rows": {
      const at = args.after === null ? rows.length : position(script, args.after) + 1;
      const added = args.texts.map((text) => newRow(script.nextId++, args.kind, text));
      edit(script, insert(script, at, added));
      return added.at(-1)!.id;
    }
    case "delete_rows": {
      // From the last one, so that each is still where it was found.
      const places = args.ids.map((id) => position(script, id));
      places.sort((a, b) => b - a);
      return edit(script, all(places.map((at) => remove(script, at))));
    }
    case "set_text":
      return patch(script, args.id, { text: args.text });
    case "set_time":
      return patch(script, args.id, {
        time: Object.keys(args.time).length > 0 ? args.time : undefined,
      });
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

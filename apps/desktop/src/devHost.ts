import {
  isEmptyView,
  mockRender,
  mockRewrite,
  TOP,
  type ChosenNotes,
  type HeardLine,
  type Kind,
  type NotesQuery,
  type Person,
  type Row,
  type ScriptView,
  type Surface,
  type SurfaceView,
  type Time,
  type Voices,
} from "@viiiv/client";
import { LOCALES, textIn, type Locale, type Text } from "@viiiv/i18n";
import type { SlotValue, UiNode } from "@viiiv/ui-tree";

import { runAccount } from "./devAccount";
import { runJoined } from "./devJoined";
import { failureOf, isBusy, lastExport, panel, run as runPlugin, send, stopJobs } from "./devPanel";
import { artifacts, castOf, SPEAKER, usualCast, type DevRow } from "./devPlugins";
import { createNotes, type DevNotes } from "./devNotes";
import { runKeybindings } from "./devKeybindings";
import { projectOf, renameScript, runProjects } from "./devProjects";
import { runRemote } from "./devRemote";
import { enabled } from "./devStore";
import { both } from "./devText";
import type { News } from "./ipc";

const MAX_WINDOW = 1_000;
const MAX_MATCHES = 100;
const CONFLICT = both("another device changed this first", "別の端末が先に変更しました");
const DEMO = /^demo-(\d+)$/;
const SAMPLE: [Kind, string][] = [
  ["section", "Opening"],
  ["line", "Hello"],
  ["line", "What a lovely day"],
  ["line", "Let’s begin"],
];

type Step = () => Step;

type Script = {
  ver: number;
  // The row 0, which holds what plugins keep for the Script.
  settings: DevRow;
  rows: DevRow[];
  // The voices that were asked for together.
  batch: ReadonlySet<number>;
  editedMs: number | null;
  nextId: number;
  undo: Step[];
  redo: Step[];
  notes: DevNotes;
};

type Args = {
  script: string;
  to: string;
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
  like: number | null;
  plugin: string;
  slot: string;
  value: SlotValue;
  surface: Surface;
  view: SurfaceView;
  views: SurfaceView[];
  rows: number[];
  row: number | null;
  ms: number;
  base: number;
  chosen: ChosenNotes;
};

let told = () => {};
const scripts = new Map<string, Script>();
// Somebody else is always at the second row of the first Script.
const COLLEAGUE: Person = { id: 1, name: "Test device 1", role: "guest", row: 2 };

const newRow = (id: number, kind: Kind, text: string): DevRow => ({
  id,
  kind,
  text,
  ext: {},
});

function create(name: string, isSample: boolean): Script {
  const demo = DEMO.exec(name);
  const seeds: [Kind, string][] = demo
    ? Array.from({ length: Number(demo[1]) }, (_, at) => ["line", `Line ${at + 1}`])
    : isSample
      ? SAMPLE
      : [];
  const rows = seeds.map(([kind, text], at) => newRow(at + 1, kind, text));
  const settings = newRow(0, "line", "");
  const editedMs = rows.length > 0 ? Date.now() : null;
  const nextId = rows.length + 1;
  const notes = createNotes(() => told());
  return { ver: 0, settings, rows, batch: new Set(), editedMs, nextId, undo: [], redo: [], notes };
}

function position({ rows }: Script, id: number) {
  const at = rows.findIndex((row) => row.id === id);
  if (at < 0) throw both(`row ${id} does not exist`, "この行はありません");
  return at;
}

function placesOf(script: Script, ids: readonly number[]) {
  const places = ids.map((id) => position(script, id));
  places.sort((a, b) => a - b);
  return places;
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

const arrange =
  (script: Script, next: DevRow[]): Step =>
  () => {
    const previous = script.rows;
    script.rows = next;
    return arrange(script, previous);
  };

const replaceSettings =
  (script: Script, next: DevRow): Step =>
  () => {
    const previous = script.settings;
    script.settings = next;
    return replaceSettings(script, previous);
  };

// Words of a language with spaces stay apart.
const join = (a: string, b: string) =>
  /[!-~]$/.test(a) && /^[!-~]/.test(b) ? `${a} ${b}` : `${a}${b}`;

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

const WAV_HEAD_BYTES = 44;
const BYTES_PER_MS = 16;
const GAP_MS = 300;

type VoicedLine = {
  row: DevRow;
  index: number;
  plugin?: string;
  audio?: Extract<UiNode<Text>, { kind: "audio" }>;
};

// The voice of each line, from the first plugin that gives it one.
const voicedLines = ({ rows, settings, ver }: Script) =>
  rows.flatMap((row, index): VoicedLine[] => {
    if (row.kind !== "line" || row.text.trim() === "") return [];
    // The voice of a line is always in its ext here, and a long Script has few of them.
    if (Object.keys(row.ext).length === 0) return [{ row, index }];
    const { plugins } = panel({ surface: "line-row", row: row.id }, row, rows, settings.ext, ver);
    for (const { plugin, tree } of plugins) {
      const audio = tree?.find((node) => node.kind === "audio");
      if (audio) return [{ row, index, plugin, audio }];
    }
    return [{ row, index }];
  });

function schedule(script: Script) {
  let end = 0;
  let isBegun = false;
  return voicedLines(script).flatMap(({ row, index, plugin, audio }): HeardLine[] => {
    const { startMs, endMs } = row.time ?? {};
    const sound = audio?.isReady ? artifacts.get(audio.artifact) : undefined;
    const own = startMs === undefined || endMs === undefined ? undefined : endMs - startMs;
    const length = sound ? (sound.byteLength - WAV_HEAD_BYTES) / BYTES_PER_MS : own;
    if (length === undefined) return [];
    const start = Math.max(end, startMs ?? end + (isBegun ? GAP_MS : 0));
    end = start + length;
    isBegun = true;
    const voice = sound ? { plugin: plugin!, artifact: audio!.artifact } : null;
    return [{ row: row.id, index, startMs: start, endMs: end, voice }];
  });
}

const missingIn = (script: Script) =>
  voicedLines(script).filter(
    ({ row, plugin, audio }) => audio && !audio.isReady && !isBusy(plugin!, row.id),
  );

function voicesOf(script: Script): Voices {
  const missing = missingIn(script);
  const failed = missing.filter(({ row, plugin }) => failureOf(plugin!, row.id) !== undefined);
  const [first] = failed;
  const batch = [...script.batch];
  const left = voicedLines(script).filter(
    ({ row, plugin }) => script.batch.has(row.id) && plugin && isBusy(plugin, row.id),
  ).length;
  return {
    missing: missing.length,
    making: left > 0 ? { done: batch.length - left, total: batch.length } : null,
    failed: first
      ? {
          count: failed.length,
          row: first.row.id,
          index: first.index,
          reason: failureOf(first.plugin!, first.row.id)!,
        }
      : null,
    lengthMs: schedule(script).at(-1)?.endMs ?? 0,
  };
}

function edit(script: Script, step: Step) {
  script.ver++;
  script.editedMs = Date.now();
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

// What plugins keep about who speaks, which a new row gets from the one it is like.
function voiceOf(script: Script, like: number | null): DevRow["ext"] {
  if (like === null) return {};
  const { ext } = script.rows[position(script, like)]!;
  const assigning = enabled("line-form");
  const speakers = enabled("speaker-picker").filter((id) => assigning.includes(id));
  return Object.fromEntries(speakers.flatMap((id) => (id in ext ? [[id, ext[id]]] : [])));
}

const spokenRows = ({ rows }: Script) =>
  rows.map((row) => ({ ...row, speaker: row.ext[SPEAKER] as string | undefined }));

const castIn = ({ settings }: Script) => castOf(settings.ext) ?? usualCast;

function rewrite(script: Script, { text, base }: Args) {
  if (script.ver > base) throw CONFLICT;
  return mockRewrite(spokenRows(script), castIn(script), text, script.ver);
}

function applyText(script: Script, args: Args) {
  const { plan, errors, rows } = rewrite(script, args);
  if (!plan) throw errors[0]!.reason;
  if (plan.added + plan.changed + plan.removed + plan.moved === 0) return;
  const next = rows.map(({ item: { kind, text, speaker }, from }): DevRow => {
    const { [SPEAKER]: _, ...ext } = from?.ext ?? {};
    const own = speaker === undefined ? ext : { ...ext, [SPEAKER]: speaker };
    const row = from ?? newRow(script.nextId++, kind, text);
    return { id: row.id, kind, text, ...(row.time && { time: row.time }), ext: own };
  });
  edit(script, arrange(script, next));
}

function scriptOf(name: string) {
  const { id: project, isDefault, scripts: names } = projectOf();
  if (!names.includes(name)) throw both("the Script does not exist", "この台本はありません");
  const isSample = isDefault && name === "default";
  const key = `${project}/${name}`;
  const script = scripts.get(key) ?? create(name, isSample);
  scripts.set(key, script);
  return { script, isSample };
}

function viewOf(name: string, query: string): ScriptView {
  const { rows, editedMs, settings } = scriptOf(name).script;
  const lines = rows.filter(({ kind }) => kind === "line");
  const wanted = query.trim().toLowerCase();
  const found = rows.find(({ text }) => text.toLowerCase().includes(wanted));
  return {
    id: name,
    preview: lines[0]?.text ?? "",
    lines: lines.length,
    lengthMs: Math.max(0, ...lines.slice(0, MAX_WINDOW).map(({ time }) => time?.endMs ?? 0)),
    editedMs,
    speakers: castOf(settings.ext)?.map((speaker) => speaker.name) ?? [],
    found: wanted === "" ? null : (found?.text ?? null),
  };
}

function replaceName({ script: name, to = null }: { script: string; to?: string | null }) {
  const { id } = projectOf();
  const { script } = scriptOf(name);
  renameScript(name, to);
  scripts.delete(`${id}/${name}`);
  if (to !== null) scripts.set(`${id}/${to}`, script);
}

function run(command: string, args: Args): unknown {
  if (command === "script_views") return projectOf().scripts.map((it) => viewOf(it, args.query));
  if (command === "rename_script" || command === "delete_script") return replaceName(args);
  if (args?.script === undefined) return runPlugin(command, args as never);
  const { script, isSample } = scriptOf(args.script);
  const { rows } = script;
  switch (command) {
    case "open_script":
      told = () => args.changed("content");
      return runPlugin("watch", { changed: () => args.changed("content") } as never);
    case "people":
      return isSample ? [COLLEAGUE] : [];
    case "select_row":
      return;
    case "window": {
      const start = Math.min(args.start, rows.length);
      const end = start + Math.min(args.count, MAX_WINDOW);
      const window = rows.slice(start, end).map((row): Row => {
        const { id, kind, text, time } = row;
        const notes = script.notes.of(row);
        return { id, kind, text, ...(time && { time }), ...(notes.length > 0 && { notes }) };
      });
      const known = new Set(args.held.length > 0 ? rows.map(({ id }) => id) : []);
      const gone = args.held.filter((id) => !known.has(id));
      const history = { canUndo: script.undo.length > 0, canRedo: script.redo.length > 0 };
      const last = { export: lastExport(), review: script.notes.review(rows), notices: [] };
      return {
        ver: script.ver,
        start,
        total: rows.length,
        rows: window,
        gone,
        ...history,
        ...last,
      };
    }
    case "panels":
      return args.views.map((view) => show(script, view));
    case "plugin_slots": {
      const before = script.undo.length;
      const asOne = () => {
        const steps = script.undo.splice(before);
        steps.reverse();
        if (steps.length > 0) script.undo.push(all(steps));
      };
      try {
        for (const row of args.rows) {
          run("plugin_slot", { ...args, view: { surface: args.surface, row } });
        }
      } catch (reason) {
        asOne();
        if (script.undo.length > before) script.undo.pop()!();
        throw reason;
      }
      return asOne();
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
        setSettings: (ext) => edit(script, replaceSettings(script, { ...script.settings, ext })),
        settings: () => script.settings.ext,
        setTime: (row, time) => patch(script, row, { time }),
        setData(plugin, value) {
          script.settings = {
            ...script.settings,
            ext: { ...script.settings.ext, [plugin]: value },
          };
        },
        check(plugin, check) {
          const keep = (exts: ReadonlyMap<number, unknown>) => {
            const steps = script.rows.flatMap((row, at) => {
              const ext = { ...row.ext, [plugin]: exts.get(row.id) };
              return exts.has(row.id) ? [replace(script, at, { ...row, ext })] : [];
            });
            if (steps.length > 0) edit(script, all(steps));
          };
          script.notes.check(plugin, check, () => script.rows, keep);
        },
        isWhole: () => missingIn(script).length === 0,
        insert(texts) {
          const added = texts.map((text) => newRow(script.nextId++, "line", text));
          edit(script, insert(script, rows.length, added));
        },
      });
    }
    case "voices":
      return voicesOf(script);
    case "update_voices": {
      const missing = missingIn(script);
      if (voicesOf(script).making === null) script.batch = new Set();
      script.batch = new Set([...script.batch, ...missing.map(({ row }) => row.id)]);
      for (const { row, plugin, audio } of missing) {
        const view = { surface: "line-row", row: row.id };
        run("plugin_action", { ...args, view, plugin: plugin!, action: audio!.action } as Args);
      }
      return;
    }
    case "stop_voices":
      stopJobs(script.batch);
      script.batch = new Set();
      return;
    case "heard": {
      const lines = schedule(script);
      const from = args.row === null ? -1 : position(script, args.row);
      const isNext = (line: HeardLine) => (from < 0 ? line.endMs > args.ms : line.index >= from);
      return { lengthMs: lines.at(-1)?.endMs ?? 0, line: lines.find(isNext) ?? null };
    }
    case "search":
      return find(script, ({ text }) => text.includes(args.query));
    case "outline":
      return find(script, ({ kind }) => kind === "section");
    case "replace_text": {
      if (args.query === "") throw both("nothing to search for", "検索する文字を入力してください");
      const steps = rows.flatMap((row, at) => {
        const text = row.text.replaceAll(args.query, args.replacement);
        return text === row.text ? [] : [replace(script, at, { ...row, text })];
      });
      if (steps.length > 0) edit(script, all(steps));
      return steps.length;
    }
    case "script_text": {
      const inLocale = (locale: Locale) =>
        mockRender(spokenRows(script), castIn(script), (name) => textIn(locale, name));
      const texts = LOCALES.map((locale) => [locale, inLocale(locale)]);
      return { ver: script.ver, text: Object.fromEntries(texts) as Text };
    }
    case "preview_text": {
      const { plan, errors } = rewrite(script, args);
      return { plan, errors };
    }
    case "apply_text":
      return applyText(script, args);
    case "insert_rows": {
      const at =
        args.after === null
          ? rows.length
          : args.after === TOP
            ? 0
            : position(script, args.after) + 1;
      const ext = args.kind === "line" ? voiceOf(script, args.like) : {};
      const added = args.texts.map((text) => ({
        ...newRow(script.nextId++, args.kind, text),
        ext,
      }));
      edit(script, insert(script, at, added));
      return added.at(-1)!.id;
    }
    case "delete_rows": {
      // From the last one, so that each is still where it was found.
      const places = args.ids.map((id) => position(script, id));
      places.sort((a, b) => b - a);
      return edit(script, all(places.map((at) => remove(script, at))));
    }
    case "duplicate_rows": {
      const places = placesOf(script, args.ids);
      const copies = places.map((at) => ({ ...rows[at]!, id: script.nextId++ }));
      return edit(script, insert(script, places.at(-1)! + 1, copies));
    }
    case "move_rows": {
      const moved = placesOf(script, args.ids).map((at) => rows[at]!);
      const ids = new Set(args.ids);
      let at =
        args.after === null
          ? rows.length - 1
          : args.after === TOP
            ? -1
            : position(script, args.after);
      while (at >= 0 && ids.has(rows[at]!.id)) at--;
      const anchor = rows[at];
      const next = rows.filter(({ id }) => !ids.has(id));
      next.splice(anchor ? next.indexOf(anchor) + 1 : 0, 0, ...moved);
      return edit(script, arrange(script, next));
    }
    case "merge_rows": {
      const places = placesOf(script, args.ids);
      const parts = places.map((at) => rows[at]!);
      if (parts.length < 2)
        throw both("choose at least two lines to merge", "結合する行を 2 行以上選んでください");
      if (parts.some(({ kind }) => kind !== "line"))
        throw both("only lines can be merged", "結合できるのは台詞だけです");
      const text = parts.map((row) => row.text).reduce(join);
      const ends = parts.flatMap(({ time }) => time?.endMs ?? []);
      const startMs = parts.find(({ time }) => time?.startMs !== undefined)?.time?.startMs;
      const time: Time = {
        ...(startMs !== undefined && { startMs }),
        ...(ends.length > 0 && { endMs: Math.max(...ends) }),
      };
      const [first, ...others] = places;
      const next = { ...parts[0]!, text, ...(Object.keys(time).length > 0 && { time }) };
      const removals = others.map((at) => remove(script, at));
      // From the last one, so that each is still where it was found.
      removals.reverse();
      return edit(script, all([...removals, replace(script, first!, next)]));
    }
    case "row_texts": {
      const wanted = new Set(args.ids);
      return rows.filter(({ id }) => wanted.has(id)).map(({ text }) => text);
    }
    case "set_text":
      return patch(script, args.id, { text: args.text });
    case "set_time":
      return patch(script, args.id, {
        time: Object.keys(args.time).length > 0 ? args.time : undefined,
      });
    case "notes":
      return script.notes.page(rows, args.query as unknown as NotesQuery);
    case "accept_notes": {
      const places = new Map(rows.map(({ id }, at) => [id, at]));
      const steps = [...script.notes.accept(rows, args.chosen)].map(([id, text]) => {
        const at = places.get(id)!;
        return replace(script, at, { ...rows[at]!, text });
      });
      return edit(script, all(steps));
    }
    case "dismiss_notes":
      return script.notes.dismiss(rows, args.chosen);
    case "stop_check":
      return script.notes.stop(args.plugin);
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
    runKeybindings(command, args) ??
    runRemote(command, args) ??
    run(command, args as Args)
  );
}

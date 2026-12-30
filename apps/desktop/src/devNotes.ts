import {
  kindOf,
  type CheckView,
  type ChosenNotes,
  type Note,
  type NoteKind,
  type NotesPage,
  type NotesQuery,
  type Review,
} from "@viiiv/client";
import { englishOf, type Text } from "@viiiv/i18n";

import type { DevRow } from "./devPlugins";
import { both } from "./devText";

const STEP_MS = 60;
const STEP_ROWS = 200;
const MAX_PAGE = 200;
const MAX_LINE = 500;

type Version = { text: string; notes: Note[] };
export type DevCheck = {
  title: Text;
  category: Text;
  rows: readonly number[];
  maxRows?: number;
  skipped?: CheckView["skipped"];
  // What the plugin keeps about each line.
  extOf?: (row: DevRow) => unknown;
};
type Finding = { find: RegExp; message: Text; replacement?: string };

export const TYPOS = both("Typos", "誤字");
export const READINGS = both("Readings", "読み");
export const PROSODIC = both("Prosody", "韻律");

// Not what the cloud finds, but enough of every kind.
const RULES: Record<string, Finding[]> = {
  [englishOf(TYPOS)]: [
    { find: /\bteh\b/, message: both("Misspelled word", "つづりの誤り"), replacement: "the" },
    {
      find: /\blovely\b/,
      message: both("Test suggestion", "テスト用の提案"),
      replacement: "beautiful",
    },
    { find: /\bbegin$/, message: both("Test issue", "テスト用の指摘") },
    {
      find: /^Line(?= \d+0$)/,
      message: both("Test suggestion", "テスト用の提案"),
      replacement: "Row",
    },
    { find: /^Line \d*5$/, message: both("Test issue", "テスト用の指摘") },
  ],
  [englishOf(PROSODIC)]: [
    {
      find: /\?\?\?/,
      message: both("The viiiv Cloud can’t read this line", "viiiv Cloud はこの行を読めません"),
    },
  ],
  [englishOf(READINGS)]: [
    { find: /^Hello/, message: both("Read as “Helo”", "「Helo」と読みます"), replacement: "Hullo" },
  ],
};
const TOO_LONG = both("longer than 500 characters", "500 文字を超えています");
const FAILS = /\boffline\b/;

const isAbout = ({ kind, category }: Pick<NotesQuery, "kind" | "category">, note: Note) =>
  kindOf(note) === kind && (category === null || category === englishOf(note.category));

let lastId = 0;
let lastCheck = 0;

// The notes of one Script. Each text of a row keeps its own, so they come back with an undo.
export function createNotes(changed: () => void) {
  const versions = new Map<number, Version[]>();
  const checks = new Map<string, CheckView>();

  const versionOf = ({ id, text }: DevRow) => versions.get(id)?.find((it) => it.text === text);
  const of = (row: DevRow) => versionOf(row)?.notes ?? [];

  function write(row: DevRow, text: string, notes: Note[]) {
    const others = (versions.get(row.id) ?? []).filter((it) => it.text !== text);
    versions.set(row.id, [...others, { text, notes }]);
  }

  function find(plugin: string, row: DevRow, category: Text) {
    const found = RULES[englishOf(category)]!.flatMap(
      ({ find: wanted, message, replacement }): Note[] => {
        const match = wanted.exec(row.text);
        if (!match) return [];
        const [start, end] = [match.index, match.index + match[0].length];
        const part = { id: ++lastId, plugin, category, start, end, message };
        return [replacement === undefined ? part : { ...part, replacement }];
      },
    );
    const kept = of(row).filter((note) => note.plugin !== plugin || note.category !== category);
    if (found.length + kept.length > 0 || versionOf(row)) write(row, row.text, [...kept, ...found]);
  }

  const listed = (rows: readonly DevRow[]) =>
    versions.size === 0
      ? []
      : rows.flatMap((row, index) => of(row).map((note) => ({ index, row, note })));

  function chosenIn(rows: readonly DevRow[], chosen: ChosenNotes) {
    const found = listed(rows).filter(({ row, note }) =>
      chosen.type === "one"
        ? row.id === chosen.row && note.id === chosen.id
        : isAbout(chosen, note) && note.id <= chosen.last,
    );
    if (found.length === 0)
      throw both(
        "this was already answered, or the line has changed",
        "すでに対応済みか、行が変更されています",
      );
    return found;
  }

  return {
    of,
    review(rows: readonly DevRow[]): Review {
      const count = (kind: NoteKind) =>
        listed(rows).filter(({ note }) => kindOf(note) === kind).length;
      return {
        issues: count("issue"),
        suggestions: count("suggestion"),
        checks: [...checks.values()],
      };
    },
    page(rows: readonly DevRow[], query: NotesQuery): NotesPage {
      const ofKind = listed(rows).filter(({ note }) => kindOf(note) === query.kind);
      const all = ofKind.filter(({ note }) => isAbout(query, note));
      const categories = [
        ...new Map(ofKind.map(({ note: { category } }) => [englishOf(category), category])),
      ];
      categories.sort(([a], [b]) => (a < b ? -1 : 1));
      const shown = all.slice(query.start, query.start + Math.min(query.count, MAX_PAGE));
      return {
        start: Math.min(query.start, all.length),
        total: all.length,
        last: all.reduce((last, { note }) => Math.max(last, note.id), 0),
        categories: categories.map(([, category]) => category),
        notes: shown.map(({ index, row, note }) => ({ index, row: row.id, text: row.text, note })),
      };
    },
    // The texts that the rows get. What else was said about them moves along.
    accept(rows: readonly DevRow[], chosen: ChosenNotes) {
      const texts = new Map<number, string>();
      const taken = chosenIn(rows, chosen);
      // From the last one, so that each is still where it was found.
      taken.reverse();
      for (const { row, note } of taken) {
        const { id, start, end, replacement = "" } = note;
        const text = texts.get(row.id) ?? row.text;
        const now = { ...row, text };
        if (!of(now).some((it) => it.id === id)) continue;
        const next = text.slice(0, start) + replacement + text.slice(end);
        const by = replacement.length - (end - start);
        const rest = of(now).flatMap((it) => {
          if (it.id === id || (it.start < end && start < it.end)) return [];
          return [it.start >= end ? { ...it, start: it.start + by, end: it.end + by } : it];
        });
        write(row, next, rest);
        texts.set(row.id, next);
      }
      return texts;
    },
    dismiss(rows: readonly DevRow[], chosen: ChosenNotes) {
      const ids = new Set(chosenIn(rows, chosen).map(({ note }) => note.id));
      for (const texts of versions.values()) {
        for (const version of texts) version.notes = version.notes.filter(({ id }) => !ids.has(id));
      }
    },
    check(
      plugin: string,
      { title, category, rows: ids, maxRows = STEP_ROWS, skipped = [], extOf }: DevCheck,
      get: () => readonly DevRow[],
      keep: (exts: ReadonlyMap<number, unknown>) => void,
    ) {
      const number = ++lastCheck;
      const total = ids.length;
      const first: CheckView = {
        number,
        plugin,
        title,
        state: "running",
        done: 0,
        total,
        skipped,
      };
      const show = (view: Partial<CheckView>) => {
        checks.set(plugin, { ...(checks.get(plugin) ?? first), ...view });
        changed();
      };
      const step = () => {
        const now = checks.get(plugin);
        if (now?.number !== number || now.state !== "running") return;
        const wanted = new Set(ids.slice(now.done, now.done + maxRows));
        const rows = get().filter(({ id }) => wanted.has(id));
        if (rows.some(({ text }) => FAILS.test(text))) {
          show({
            state: "failed",
            error: both(
              "Can’t reach the viiiv Cloud. Check your connection",
              "viiiv Cloud に接続できません。通信環境を確認してください",
            ),
          });
          return;
        }
        const long = rows.filter(({ text }) => text.length > MAX_LINE).length;
        for (const row of rows) if (row.text.length <= MAX_LINE) find(plugin, row, category);
        if (extOf) {
          keep(new Map(rows.map((row) => [row.id, extOf(row)])));
        }
        const count = (now.skipped.find(({ reason }) => reason === TOO_LONG)?.count ?? 0) + long;
        const done = now.done + wanted.size;
        show({
          done,
          skipped: [...skipped, ...(count > 0 ? [{ reason: TOO_LONG, count }] : [])],
          state: done < ids.length ? "running" : "done",
        });
        setTimeout(step, STEP_MS);
      };
      checks.set(plugin, first);
      setTimeout(step, STEP_MS);
    },
    stop(plugin: string) {
      const check = checks.get(plugin);
      if (check?.state === "running") checks.set(plugin, { ...check, state: "stopped" });
    },
  };
}

export type DevNotes = ReturnType<typeof createNotes>;

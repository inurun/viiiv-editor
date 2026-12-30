// What a plugin says about a part of the text of a row. With `replacement` it is a Suggestion, else an Issue.
export type Note = {
  id: number;
  plugin: string;
  category: string;
  // In UTF-16, as strings count here. Both are the same if it is about the whole row.
  start: number;
  end: number;
  message: string;
  replacement?: string;
};

export type NoteKind = "issue" | "suggestion";

// Null stands for every category.
export type NotesQuery = {
  kind: NoteKind;
  category: string | null;
  start: number;
  count: number;
};

export type ListedNote = { index: number; row: number; text: string; note: Note };

// `last` is the highest id of all that the query is about, so that later ones are not taken unseen.
export type NotesPage = {
  start: number;
  total: number;
  last: number;
  categories: string[];
  notes: ListedNote[];
};

export type NotesList = NotesPage & { query: NotesQuery };

// What a person accepts or dismisses.
export type ChosenNotes =
  | { type: "one"; row: number; id: number }
  | { type: "all"; kind: NoteKind; category: string | null; last: number };

// How far the last check of a plugin is, or how it ended. A later one has a higher number.
export type CheckView = {
  number: number;
  plugin: string;
  title: string;
  state: "running" | "done" | "stopped" | "failed";
  done: number;
  total: number;
  // Lines that were left out.
  skipped: { reason: string; count: number }[];
  error?: string;
};

export type Review = { issues: number; suggestions: number; checks: CheckView[] };

export const NO_REVIEW: Review = { issues: 0, suggestions: 0, checks: [] };

export const kindOf = ({ replacement }: Note): NoteKind =>
  replacement === undefined ? "issue" : "suggestion";

// The text around what a note is about. An Issue without a part is about all of it.
export function partsAround(text: string, { start, end, replacement }: Note) {
  if (start === end && replacement === undefined) return { before: "", part: text, after: "" };
  return { before: text.slice(0, start), part: text.slice(start, end), after: text.slice(end) };
}

const isInsidePair = (text: string, at: number) => {
  const code = text.charCodeAt(at);
  return code >= 0xdc00 && code <= 0xdfff;
};

// The end of a long text, for where there is only one line for it.
export function shortenStart(text: string, max: number) {
  if (text.length <= max) return text;
  const at = text.length - max;
  return `…${text.slice(isInsidePair(text, at) ? at + 1 : at)}`;
}

export type Marked = { text: string; kinds: readonly NoteKind[] };

// The text in pieces, each with the kinds of the notes that are about it.
export function markNotes(text: string, notes: readonly Note[]): readonly Marked[] {
  const ranges = notes.map((note) => {
    const { before, part } = partsAround(text, note);
    const start = before.length;
    const kind = kindOf(note);
    if (part !== "") return { kind, from: start, to: start + part.length };
    // What is only added has no part of its own, so the character before it stands for it, or else the first one.
    if (start === 0)
      return { kind, from: 0, to: Math.min(text.length, isInsidePair(text, 1) ? 2 : 1) };
    return { kind, from: start - (isInsidePair(text, start - 1) ? 2 : 1), to: start };
  });
  const cuts = [...new Set([0, text.length, ...ranges.flatMap(({ from, to }) => [from, to])])];
  cuts.sort((a, b) => a - b);
  return cuts.slice(1).map((to, at) => {
    const from = cuts[at]!;
    const kinds = ranges.filter((range) => range.from <= from && range.to >= to);
    return { text: text.slice(from, to), kinds: [...new Set(kinds.map(({ kind }) => kind))] };
  });
}

const lines = (count: number) => `${count.toLocaleString("en-US")} line${count === 1 ? "" : "s"}`;

// One line about a check, and why some lines were left out.
export function describeCheck({ title, state, done, total, skipped, error }: CheckView) {
  const progress = `${done.toLocaleString("en-US")} of ${lines(total)}`;
  const states = {
    running: `${title}… ${progress}`,
    done: `${title}: done, ${lines(total)}`,
    stopped: `${title}: stopped after ${progress}`,
    failed: `${title}: ${error ?? "failed"}`,
  };
  return {
    status: states[state],
    skipped: skipped.map(({ reason, count }) => `${lines(count)} not checked: ${reason}`),
  };
}

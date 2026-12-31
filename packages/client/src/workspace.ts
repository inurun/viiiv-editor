import type { Text } from "@viiiv/i18n";
import type { Slots, SlotValue } from "@viiiv/ui-tree";

import type { Held } from "./held.ts";
import type { ChosenNotes, NotesList, NotesQuery, Review } from "./notes.ts";
import type { ExportView, Kind, Row, Surface, SurfaceView } from "./panel.ts";
import type { Panels } from "./panels.ts";
import type { People } from "./people.ts";
import type { Playback, Voices } from "./playback.ts";
import type { Rows } from "./rows.ts";
import type { ScriptText, TextPreview } from "./scriptText.ts";
import type { Selection } from "./selection.ts";
import type { Value } from "./value.ts";

// The name of a Script. A Host tells no device where its files are.
export type ScriptKey = { projectId: string; scriptId: string };

// Stands for the row before the first one, which no person sees.
export const TOP = 0;

export type History = { canUndo: boolean; canRedo: boolean };

export const NO_HISTORY: History = { canUndo: false, canRedo: false };

// What a person should know about files that something other than viiiv has written.
// A later one has a higher number.
export type Notice = { number: number; text: Text };

const told = new Set<string>();

// Tells each notice once, however often the Script is opened.
export function watchNotices(
  { at, notices }: Pick<Workspace, "at" | "notices">,
  tell: (text: Text) => void,
) {
  const hear = () => {
    for (const { number, text } of notices.get()) {
      const key = `${at.projectId}/${at.scriptId}/${number}`;
      if (told.has(key)) continue;
      told.add(key);
      tell(text);
    }
  };
  hear();
  return notices.subscribe(hear);
}

// A row whose text has what a person looks for.
export type Match = { index: number; id: number; text: string };

// Everything that the screen of one open Script needs.
export type Workspace = {
  at: ScriptKey;
  rows: Rows<Row>;
  selection: Selection;
  panels: Panels;
  people: People;
  slots: Slots;
  // The number of actions that the Host has not answered yet.
  waiting: Value<number>;
  // Why the last action failed. Empty if it did not.
  error: Value<Text>;
  // The rows that were asked for last.
  range: () => { start: number; count: number };
  show: (start: number, count: number) => void;
  select: (id: number | null) => void;
  act: (view: SurfaceView, plugin: string, action: string) => void;
  // One row for each text, after a row, after `TOP` or at the end. They get the speaker of `like`.
  // Tells the last of them, or null if the Host refused.
  insert: (
    after: number | null,
    kind: Kind,
    texts: readonly string[],
    like?: number,
  ) => Promise<number | null>;
  // Each of these tells whether the Host did it, and one undo takes all of it back.
  duplicate: (rows: readonly number[]) => Promise<boolean>;
  merge: (rows: readonly number[]) => Promise<boolean>;
  // In the order of the Script, below a row, after `TOP` or at the end.
  move: (rows: readonly number[], after: number | null) => Promise<boolean>;
  setSlots: (
    at: { surface: Surface; plugin: string; slot: string },
    rows: readonly number[],
    value: SlotValue,
  ) => Promise<boolean>;
  // The texts of the rows in the order of the Script. Null if they cannot be told.
  texts: (rows: readonly number[]) => Promise<readonly string[] | null>;
  // The first rows whose text has `query`, wherever they are. Rejects with the reason if they cannot be told.
  search: (query: string) => Promise<readonly Match[]>;
  // The sections, which divide the Script. Rejects with the reason if they cannot be told.
  outline: () => Promise<readonly Match[]>;
  // Changes every row that has `query`, and one undo takes all of it back.
  replace: (query: string, replacement: string) => Promise<boolean>;
  // The whole Script as one text, with what is being typed. The next two take it back with the version that
  // came with it. Each of the three rejects with the reason, such as a change by somebody else since.
  scriptText: () => Promise<ScriptText>;
  previewText: (text: string, base: number) => Promise<TextPreview>;
  // Applies all of it or nothing, and one undo takes all of it back.
  applyText: (text: string, base: number) => Promise<void>;
  // Tells whether the Host removed them.
  remove: (rows: readonly number[]) => Promise<boolean>;
  // How many Issues and Suggestions there are, and how the checks go.
  review: Value<Review>;
  // The part of their list that was asked for last. Null until it is there.
  notes: Value<NotesList | null>;
  // Keeps up with this part of the list, until another one is asked for or the returned function is called.
  showNotes: (query: NotesQuery) => () => void;
  // Puts Suggestions into the Script. One undo takes all of them back.
  accept: (chosen: ChosenNotes) => Promise<boolean>;
  dismiss: (chosen: ChosenNotes) => Promise<boolean>;
  stopCheck: (plugin: string) => void;
  // Keeps up with what is gone until the returned function is called.
  hold: Held["hold"];
  // Whether this person has something to undo or redo.
  history: Value<History>;
  undo: () => void;
  redo: () => void;
  // The export that was started last. Undefined until the Host has told.
  exporting: Value<ExportView | null | undefined>;
  // The last ones, the newest at the end.
  notices: Value<readonly Notice[]>;
  // Plays the lines one after the other.
  playback: Playback;
  // What there is to hear and to make. Null until the Host has told.
  voices: Value<Voices | null>;
  // Keeps up with the voices until the returned function is called.
  watchVoices: () => () => void;
  // Makes all that are missing or out of date.
  updateVoices: () => Promise<void>;
  stopVoices: () => void;
  artifact: (plugin: string, path: string) => Promise<Uint8Array>;
};

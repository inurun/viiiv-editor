import type { Slots, SlotValue } from "@viiiv/ui-tree";

import type { Held } from "./held.ts";
import type { Kind, Row, Surface, SurfaceView } from "./panel.ts";
import type { Panels } from "./panels.ts";
import type { People } from "./people.ts";
import type { Rows } from "./rows.ts";
import type { Selection } from "./selection.ts";
import type { Value } from "./value.ts";

// The name of a Script. A Host tells no device where its files are.
export type ScriptKey = { projectId: string; scriptId: string };

// Stands for the row before the first one, which no person sees.
export const TOP = 0;

export type History = { canUndo: boolean; canRedo: boolean };

export const NO_HISTORY: History = { canUndo: false, canRedo: false };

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
  error: Value<string>;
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
  // Tells whether the Host removed them.
  remove: (rows: readonly number[]) => Promise<boolean>;
  // Keeps up with what is gone until the returned function is called.
  hold: Held["hold"];
  // Whether this person has something to undo or redo.
  history: Value<History>;
  undo: () => void;
  redo: () => void;
  artifact: (plugin: string, path: string) => Promise<Uint8Array>;
};

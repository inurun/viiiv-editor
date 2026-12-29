import type { Slots } from "@viiiv/ui-tree";

import type { Held } from "./held.ts";
import type { Kind, Row, SurfaceView } from "./panel.ts";
import type { Panels } from "./panels.ts";
import type { People } from "./people.ts";
import type { Rows } from "./rows.ts";
import type { Selection } from "./selection.ts";
import type { Value } from "./value.ts";

// The name of a Script. A Host tells no device where its files are.
export type ScriptKey = { projectId: string; scriptId: string };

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
  // One row for each text, after a row or at the end. Tells the last of them, or null if the Host refused.
  insert: (after: number | null, kind: Kind, texts: readonly string[]) => Promise<number | null>;
  // Tells whether the Host removed them.
  remove: (rows: readonly number[]) => Promise<boolean>;
  // Keeps up with what is gone until the returned function is called.
  hold: Held["hold"];
  undo: () => void;
  redo: () => void;
  artifact: (plugin: string, path: string) => Promise<Uint8Array>;
};

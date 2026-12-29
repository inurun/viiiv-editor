import type { Slots } from "@viiiv/ui-tree";

import type { Kind, Panel, Row, Surface, SurfaceView } from "./panel.ts";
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
  // Where the panel is, next to the selection.
  surface: Value<Surface>;
  panel: Value<Panel | null>;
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
  look: (surface: Surface) => void;
  act: (view: SurfaceView, plugin: string, action: string) => void;
  insert: (after: number | null, kind: Kind) => void;
  remove: (row: number) => void;
  undo: () => void;
  redo: () => void;
  artifact: (plugin: string, path: string) => Promise<Uint8Array>;
};

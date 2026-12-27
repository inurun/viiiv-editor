import type { Kind, Panel, Row, Rows, Selection, Value } from "@viiiv/client";
import type { Slots } from "@viiiv/ui-tree";

// Everything that the screen of one open Script needs.
export type Workspace = {
  id: string;
  rows: Rows<Row>;
  selection: Selection;
  panel: Value<Panel | null>;
  slots: Slots;
  // The number of actions that the Host has not answered yet.
  waiting: Value<number>;
  // Why the last action failed. Empty if it did not.
  error: Value<string>;
  // The rows that were asked for last.
  range: () => { start: number; count: number };
  show: (start: number, count: number) => void;
  select: (id: number | null) => void;
  act: (row: number, plugin: string, action: string) => void;
  insert: (after: number | null, kind: Kind) => void;
  remove: (row: number) => void;
  undo: () => void;
  redo: () => void;
  artifact: (plugin: string, path: string) => Promise<Uint8Array>;
};

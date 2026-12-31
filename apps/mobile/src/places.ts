import type { Surface } from "@viiiv/client";

// Where this app shows a surface: in each row, in the form of a line, in a sheet about a line,
// as a tab of the sheet about the Script, or in a place of its own.
type Place = "row" | "form" | "line-sheet" | "tab" | "own";

const PLACES: Record<Surface, Place> = {
  "line-row": "row",
  "line-form": "form",
  "line-popover": "line-sheet",
  inspector: "line-sheet",
  drawer: "line-sheet",
  "speaker-picker": "tab",
  "bottom-panel": "own",
  "timeline-track": "own",
  "mode-view": "tab",
  "export-target": "own",
  "settings-page": "tab",
  "plugin-page": "own",
  modal: "tab",
  "review-panel": "own",
};

const at = (place: Place) =>
  (Object.keys(PLACES) as Surface[]).filter((surface) => PLACES[surface] === place);

export const LINE_SHEETS = at("line-sheet");
export const TABS = at("tab");

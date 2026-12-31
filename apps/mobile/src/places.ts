import type { Surface } from "@viiiv/client";

// Where this app shows a surface: in each row, in the form of a line, in a sheet about a line,
// or as a tab of the sheet about the Script.
type Place = "row" | "form" | "line-sheet" | "tab" | "none";

const PLACES: Record<Surface, Place> = {
  "line-row": "row",
  "line-form": "form",
  "line-popover": "line-sheet",
  inspector: "line-sheet",
  drawer: "line-sheet",
  "speaker-picker": "tab",
  "bottom-panel": "tab",
  "timeline-track": "tab",
  "mode-view": "tab",
  "export-target": "tab",
  "settings-page": "tab",
  "plugin-page": "tab",
  modal: "tab",
  // What a check finds has no place here yet.
  "review-panel": "none",
};

const at = (place: Place) =>
  (Object.keys(PLACES) as Surface[]).filter((surface) => PLACES[surface] === place);

export const LINE_SHEETS = at("line-sheet");
export const TABS = at("tab");

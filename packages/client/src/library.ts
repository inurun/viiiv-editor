import type { Text } from "@viiiv/i18n";
import { useEffect, useState } from "react";

import type { Panel } from "./panel.ts";
import type { Workspace } from "./workspace.ts";

// What the list of Scripts tells about one. `found` is the first line that has what was looked for.
export type ScriptView = {
  id: string;
  preview: string;
  lines: number;
  // Null if no line has a time.
  lengthMs: number | null;
  editedMs: number | null;
  // The names of those that were set up for it.
  speakers: Text[];
  found: string | null;
};

export type ScriptOrder = "name" | "edited";

const ORDERS: Record<ScriptOrder, (a: ScriptView, b: ScriptView) => number> = {
  name: (a, b) => a.id.localeCompare(b.id),
  edited: (a, b) => (b.editedMs ?? 0) - (a.editedMs ?? 0),
};

// Stands for a Script until the Host has told more.
export const nameOnly = (id: string): ScriptView => ({
  id,
  preview: "",
  lines: 0,
  lengthMs: null,
  editedMs: null,
  speakers: [],
  found: null,
});

// Those whose name or text has `query`.
export function arrangeScripts(views: readonly ScriptView[], query: string, order: ScriptOrder) {
  const wanted = query.trim().toLowerCase();
  const found = views.filter(
    ({ id, found: text }) => text !== null || id.toLowerCase().includes(wanted),
  );
  found.sort(ORDERS[order]);
  return found;
}

export function formatLength(ms: number | null) {
  if (!ms) return "–";
  const seconds = Math.round(ms / 1_000);
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;
}

const FAR = 24;
const KEPT = 16;

// The text around the first place that has `query`, which would not be seen far into a long line.
export function partsFound(text: string, query: string) {
  const wanted = query.trim().toLowerCase();
  const at = wanted === "" ? -1 : text.toLowerCase().indexOf(wanted);
  if (at < 0) return { before: text, part: "", after: "" };
  const from = at > FAR ? at - KEPT : 0;
  return {
    before: `${from > 0 ? "…" : ""}${text.slice(from, at)}`,
    part: text.slice(at, at + wanted.length),
    after: text.slice(at + wanted.length),
  };
}

// The Host reads every Script for each query.
const TYPING_MS = 250;

export function useSettled(query: string) {
  const [settled, setSettled] = useState(query);
  useEffect(() => {
    const timer = setTimeout(() => setSettled(query), TYPING_MS);
    return () => clearTimeout(timer);
  }, [query]);
  // Nothing to search for needs no wait.
  return query === "" ? "" : settled;
}

export type Media = "audio" | "image" | "video";
// `path` is seen from the folder of the Project, with `/` between the folders.
export type Asset = { path: string; media: Media; bytes: number; editedMs: number | null };
// `isCut` says that the Project has more files than were looked at.
export type Assets = { files: Asset[]; isCut: boolean };

export function findAssets(files: readonly Asset[], media: Media | "all", query: string) {
  const wanted = query.trim().toLowerCase();
  return files.filter(
    (it) => (media === "all" || it.media === media) && it.path.toLowerCase().includes(wanted),
  );
}

const UNITS = ["KB", "MB", "GB"];

export function formatSize(bytes: number) {
  let size = bytes / 1_000;
  let unit = 0;
  for (; size >= 999.5 && unit < UNITS.length - 1; unit++) size /= 1_000;
  return `${size < 9.95 ? size.toFixed(1) : Math.round(size)} ${UNITS[unit]}`;
}

export function splitPath(path: string) {
  const at = path.lastIndexOf("/") + 1;
  return { folder: path.slice(0, at), name: path.slice(at) };
}

export const TEMPLATES = "viiiv.templates";
export const SETTINGS_PAGE = { surface: "settings-page", row: null } as const;
const APPLY = "apply:";

// The plugin tells its templates only to an open Script.
export function templatesIn(panel: Panel | null) {
  const tree = panel?.plugins.find(({ plugin }) => plugin === TEMPLATES)?.tree ?? [];
  return tree.flatMap((node) =>
    node.kind === "button" && node.action.startsWith(APPLY)
      ? [node.action.slice(APPLY.length)]
      : [],
  );
}

export const applyTemplate = ({ act }: Workspace, template: string) =>
  act(SETTINGS_PAGE, TEMPLATES, `${APPLY}${template}`);

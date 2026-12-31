import assert from "node:assert/strict";
import { test } from "node:test";

import {
  arrangeScripts,
  findAssets,
  formatLength,
  formatSize,
  nameOnly,
  partsFound,
  splitPath,
} from "../src/library.ts";
import { outlineAround } from "../src/outline.ts";
import type { Row } from "../src/panel.ts";
import { createRows } from "../src/rows.ts";

test("Scripts are found by their name or by what the Host found in them, in either order", () => {
  const views = [
    { ...nameOnly("b"), editedMs: 1 },
    { ...nameOnly("a"), editedMs: 2, found: "a rainbow" },
    { ...nameOnly("Rain"), editedMs: null },
  ];
  const ids = (query: string, order: "name" | "edited") =>
    arrangeScripts(views, query, order).map(({ id }) => id);
  assert.deepEqual(ids("", "edited"), ["a", "b", "Rain"]);
  assert.deepEqual(ids(" RAIN", "name"), ["a", "Rain"]);
  assert.equal(views[0]!.id, "b", "what the Host told stays as it was");
});

test("a match far into a long line is kept in sight", () => {
  assert.deepEqual(partsFound("Ab", "B "), { before: "A", part: "b", after: "" });
  assert.deepEqual(partsFound("ab", ""), { before: "ab", part: "", after: "" });
  const far = partsFound(`${"x".repeat(30)}yz`, "y");
  assert.deepEqual(far, { before: `…${"x".repeat(16)}`, part: "y", after: "z" });
});

test("lengths, sizes and paths are told as a person reads them", () => {
  assert.deepEqual([null, 0, 61_400].map(formatLength), ["–", "–", "1:01"]);
  assert.deepEqual([500, 12_300, 999_600].map(formatSize), ["0.5 KB", "12 KB", "1.0 MB"]);
  assert.deepEqual(splitPath("a/b/c.wav"), { folder: "a/b/", name: "c.wav" });
  const files = [
    { path: "bgm/A.wav", media: "audio", bytes: 1, editedMs: null },
    { path: "a.png", media: "image", bytes: 1, editedMs: null },
  ] as const;
  const paths = (media: "all" | "image") => findAssets(files, media, "A").map(({ path }) => path);
  assert.deepEqual(paths("all"), ["bgm/A.wav", "a.png"]);
  assert.deepEqual(paths("image"), ["a.png"]);
});

const row = (id: number): Row => ({ id, kind: id === 12 ? "section" : "line", text: `${id}` });
const section = (index: number) => ({ index, id: index + 1, text: "s" });

test("the outline has the rows around the screen once, between the other sections", () => {
  const rows = createRows<Row>();
  rows.load({ start: 10, total: 100, rows: [11, 12, 13, 14].map(row) });
  const sections = [section(0), section(11), section(50)];
  const { above, below, entries } = outlineAround(rows, sections, { first: 1, count: 2 });
  assert.deepEqual([above, below], [11, 87]);
  assert.deepEqual(
    entries.map(({ id, isSection }) => [id, isSection]),
    [
      [1, true],
      [12, true],
      [13, false],
      [51, true],
    ],
  );
});

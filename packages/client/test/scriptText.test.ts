import assert from "node:assert/strict";
import { test } from "node:test";

import { englishOf, wordsOf } from "@viiiv/i18n";

import { mockRender, mockRewrite } from "../src/mockText.ts";
import { changesOf, sidesOf } from "../src/scriptText.ts";

const cast = [{ id: "a", name: { en: "Ann", ja: "アン" } }];
const rows = [
  { id: 1, kind: "section" as const, text: "Start" },
  { id: 2, kind: "line" as const, text: "Hello", speaker: "a" },
  { id: 3, kind: "line" as const, text: "10:30\nnow" },
  { id: 4, kind: "line" as const, text: "End" },
];
const TEXT = "# Start\nAnn: Hello\n: 10:30\n| now\nEnd";
const rewrite = (text: string) => mockRewrite(rows, cast, text, 1);

test("a text that nobody changed changes nothing, in any language", () => {
  assert.equal(mockRender(rows, cast, englishOf), TEXT);
  for (const text of [TEXT, TEXT.replace("Ann:", "アン："), `${TEXT}\r\n\r\n`]) {
    const { plan, rows: written } = rewrite(text);
    assert.deepEqual(plan?.differences, []);
    assert.deepEqual(
      written.map(({ from }) => from?.id),
      [1, 2, 3, 4],
    );
  }
});

test("a row that has changed or moved is still the same row", () => {
  const { plan, rows: written } = rewrite("End\n# Start\nAnn: Hi\n: 10:30\n| now\nnew");
  assert.deepEqual(
    written.map(({ from }) => from?.id),
    [4, 1, 2, 3, undefined],
  );
  assert.deepEqual([plan!.added, plan!.changed, plan!.removed], [1, 1, 0]);
  const changed = plan!.differences.find(({ row }) => row === 2)!;
  assert.ok(changesOf(changed).includes("changed"));
  const t = wordsOf("en");
  assert.deepEqual(sidesOf(t, changed), { before: "Ann: Hello", after: "Ann: Hi" });
  const gone = rewrite("# Start").plan!.differences.at(-1)!;
  assert.deepEqual(changesOf(gone), ["removed"]);
  assert.deepEqual(sidesOf(t, gone), { before: "End", after: null });
});

test("a row that was only moved is shown once", () => {
  const side = { speaker: "Ann", text: "a" };
  const moved = {
    kind: "line",
    line: 1,
    row: 1,
    before: side,
    after: side,
    isMoved: true,
  } as const;
  assert.deepEqual(changesOf(moved), ["moved"]);
  assert.deepEqual(sidesOf(wordsOf("en"), moved), { before: null, after: "Ann: a" });
  assert.deepEqual(changesOf({ ...moved, isMoved: false }), ["changed"]);
});

test("every line that is wrong is told", () => {
  const { plan, errors } = rewrite("| a\nBob: b\nfine\n\n| c");
  assert.equal(plan, null);
  assert.deepEqual(
    errors.map(({ line }) => line),
    [1, 2, 5],
  );
});

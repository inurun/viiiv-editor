import assert from "node:assert/strict";
import { test } from "node:test";

import { wordsOf } from "@viiiv/i18n";

import {
  describeCheck,
  markNotes,
  partsAround,
  shortenStart,
  type CheckView,
  type Note,
} from "../src/notes.ts";

const note = (start: number, end: number, replacement?: string): Note => ({
  id: 1,
  plugin: "p",
  category: "Typos",
  start,
  end,
  message: "",
  ...(replacement !== undefined && { replacement }),
});

test("the text is cut where notes begin and end, also where they overlap", () => {
  const marks = markNotes("abcdef", [note(1, 4, "x"), note(3, 5)]);
  assert.deepEqual(marks, [
    { text: "a", kinds: [] },
    { text: "bc", kinds: ["suggestion"] },
    { text: "d", kinds: ["suggestion", "issue"] },
    { text: "e", kinds: ["issue"] },
    { text: "f", kinds: [] },
  ]);
});

test("a note without a part marks the whole row, and an addition the character before it", () => {
  assert.deepEqual(markNotes("ab", [note(0, 0)]), [{ text: "ab", kinds: ["issue"] }]);
  assert.deepEqual(markNotes("a𠮷b", [note(3, 3, "x")]), [
    { text: "a", kinds: [] },
    { text: "𠮷", kinds: ["suggestion"] },
    { text: "b", kinds: [] },
  ]);
  assert.deepEqual(markNotes("ab", [note(0, 0, "x")])[0], { text: "a", kinds: ["suggestion"] });
  assert.deepEqual(markNotes("🎤b", [note(0, 0, "x")]), [
    { text: "🎤", kinds: ["suggestion"] },
    { text: "b", kinds: [] },
  ]);
  assert.deepEqual(partsAround("ab", note(1, 1, "x")), { before: "a", part: "", after: "b" });
});

test("a long start is cut without breaking a character", () => {
  assert.equal(shortenStart("abc", 3), "abc");
  assert.equal(shortenStart("abcd", 3), "…bcd");
  assert.equal(shortenStart("a𠮷bc", 3), "…bc");
});

test("a check tells how far it is, why it failed and what it left out", () => {
  const t = wordsOf("en");
  const check: CheckView = {
    number: 1,
    plugin: "p",
    title: { en: "Checking typos", ja: "誤字のチェック" },
    state: "running",
    done: 200,
    total: 1_000,
    skipped: [{ reason: "longer than 500 characters", count: 1 }],
  };
  assert.deepEqual(describeCheck(t, check), {
    status: "Checking typos… 200 of 1,000 lines",
    skipped: ["1 line left out: longer than 500 characters"],
  });
  const failed = describeCheck(t, { ...check, state: "failed", error: "Sign in" });
  assert.equal(failed.status, "Checking typos: Sign in");
  assert.equal(
    describeCheck(t, { ...check, state: "done" }).status,
    "Checking typos: done, 1,000 lines",
  );
  assert.equal(
    describeCheck(wordsOf("ja"), check).status,
    "誤字のチェック：1,000 行中 200 行まで完了…",
  );
});

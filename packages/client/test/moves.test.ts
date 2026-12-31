import assert from "node:assert/strict";
import { test } from "node:test";

import { TOP } from "../src/index.ts";

import { arrange, isInPlace, neighbour } from "../src/moves.ts";

const view = { start: 0, total: 9, ids: [1, 2, 3, 4, 5] };
const later = { ...view, start: 20 };

test("moved rows keep their order below the row that they are dropped at", () => {
  for (const [moved, after, expected] of [
    [[3], TOP, "31245"],
    [[5, 2], 3, "13254"],
    [[2, 3], 3, "12345"],
    [[1, 3], 1, "13245"],
  ] as const) {
    const ids = new Set(moved);
    assert.equal(arrange(view, ids, after).join(""), expected);
    assert.equal(isInPlace(view, ids, after), expected === "12345");
  }
  assert.equal(isInPlace(view, new Set([2, 9]), 1), false);
});

test("rows pass the one above or below, and none that is not there", () => {
  assert.equal(neighbour(view, [3], -1), 1);
  assert.equal(neighbour(view, [2], -1), TOP);
  assert.equal(neighbour(later, [2], -1), null);
  assert.equal(neighbour(view, [1], -1), null);
  assert.equal(neighbour(view, [2, 3], 1), 4);
  assert.equal(neighbour(view, [5], 1), null);
  assert.equal(neighbour(view, [9], 1), null);
});

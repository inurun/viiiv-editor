import assert from "node:assert/strict";
import { test } from "node:test";

import { barAt, paint, rangeAround, valueAt, visibleRange } from "../src/index.ts";

test("visible rows depend on the viewport, not on the row count", () => {
  for (const count of [100, 50_000]) {
    assert.deepEqual(visibleRange(320, 600, 32, count), { start: 10, end: 29 });
  }
  assert.deepEqual(visibleRange(10_000, 600, 32, 3), { start: 3, end: 3 });
});

test("pointer positions are clamped to the bars", () => {
  assert.equal(barAt(-5, 100, 4), 0);
  assert.equal(barAt(100, 100, 4), 3);
  assert.equal(valueAt(2, 0.5, 2), 2);
  assert.deepEqual(paint([1, 2, 3], 1, 0), [1, 0, 3]);
});

test("rows are loaded again only when the list comes near the end of the loaded ones", () => {
  const margins = { buffer: 50, margin: 10 };
  const near = (start: number) =>
    rangeAround({ start, end: start + 20 }, { start: 100, count: 120 }, 1_000, margins);
  assert.equal(near(150), null);
  assert.deepEqual(near(195), { start: 145, count: 120 });
  assert.deepEqual(near(105), { start: 55, count: 120 });
  assert.equal(rangeAround({ start: 0, end: 5 }, { start: 0, count: 100 }, 5, margins), null);
});

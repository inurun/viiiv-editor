import assert from "node:assert/strict";
import { test } from "node:test";

import { barAt, paint, valueAt, visibleRange } from "../src/index.ts";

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

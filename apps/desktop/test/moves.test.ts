import { TOP } from "@viiiv/client";
import { expect, test } from "vitest";

import { arrange, isInPlace, neighbour } from "../src/script/moves";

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
    expect(arrange(view, ids, after).join("")).toBe(expected);
    expect(isInPlace(view, ids, after)).toBe(expected === "12345");
  }
  expect(isInPlace(view, new Set([2, 9]), 1)).toBe(false);
});

test("rows pass the one above or below, and none that is not there", () => {
  expect(neighbour(view, [3], -1)).toBe(1);
  expect(neighbour(view, [2], -1)).toBe(TOP);
  expect(neighbour(later, [2], -1)).toBeNull();
  expect(neighbour(view, [1], -1)).toBeNull();
  expect(neighbour(view, [2, 3], 1)).toBe(4);
  expect(neighbour(view, [5], 1)).toBeNull();
  expect(neighbour(view, [9], 1)).toBeNull();
});

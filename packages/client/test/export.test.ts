import assert from "node:assert/strict";
import { test } from "node:test";

import { createValue, watchExport, type ExportView } from "../src/index.ts";

const exported = (number: number, state: ExportView["state"]): ExportView => ({
  number,
  file: "default.wav",
  state,
  done: 1,
  total: 1,
  percent: 100,
});

function watch(first: ExportView | null | undefined) {
  const exporting = createValue(first);
  const ended: number[] = [];
  watchExport(exporting, ({ number }) => ended.push(number));
  return { exporting, ended };
}

test("an export that ended before the Host told about it is not news, but a later one is", () => {
  for (const state of ["done", "failed"] as const) {
    const { exporting, ended } = watch(undefined);
    exporting.set(exported(1, state));
    exporting.set(exported(1, state));
    assert.deepEqual(ended, []);
    exporting.set(exported(2, "running"));
    exporting.set(exported(2, state));
    exporting.set(exported(3, state));
    assert.deepEqual(ended, [2, 3]);
  }
});

test("an export that still runs or comes after none is told about when it ends", () => {
  for (const first of [exported(1, "running"), null]) {
    const { exporting, ended } = watch(undefined);
    exporting.set(first);
    exporting.set(exported(1, "done"));
    assert.deepEqual(ended, [1]);
  }
  const { exporting, ended } = watch(exported(1, "done"));
  exporting.set(exported(1, "done"));
  assert.deepEqual(ended, []);
});

import assert from "node:assert/strict";
import { test } from "node:test";

import { createRows } from "../src/rows.ts";
import { createSelection } from "../src/selection.ts";
import { createValue } from "../src/value.ts";

type Row = { id: number; text: string; pitch: number[] | null };

const row = (id: number, text = `${id}`): Row => ({ id, text, pitch: [id] });
const window = (rows: Row[], start = 0) => ({ start, total: 50_000, rows });

test("reloading equal rows notifies nothing and keeps references", () => {
  const rows = createRows<Row>();
  rows.load(window([row(1), row(2)]));
  const [first, view] = [rows.get(1), rows.view()];
  let notified = 0;
  rows.subscribe(1, () => notified++);
  rows.subscribeView(() => notified++);
  rows.load(window([row(1), row(2)]));
  assert.equal(notified, 0);
  assert.equal(rows.get(1), first);
  assert.equal(rows.view(), view);
});

test("only the changed row is notified", () => {
  const rows = createRows<Row>();
  rows.load(window([row(1), row(2)]));
  const notified: number[] = [];
  for (const id of [1, 2]) rows.subscribe(id, () => notified.push(id));
  rows.load(window([row(1), row(2, "edited")]));
  assert.deepEqual(notified, [2]);
});

test("rows outside the window are dropped", () => {
  const rows = createRows<Row>();
  rows.load(window([row(1), row(2)]));
  rows.load(window([row(3)], 2));
  assert.deepEqual([rows.get(1), rows.get(2), rows.get(3)?.id], [undefined, undefined, 3]);
});

test("setting an equal value notifies nothing and keeps the reference", () => {
  const value = createValue<Row | null>(row(1));
  const first = value.get();
  let notified = 0;
  value.subscribe(() => notified++);
  value.set(row(1));
  assert.equal(value.get(), first);
  assert.equal(notified, 0);
  value.set(null);
  assert.equal(notified, 1);
});

test("selecting notifies only the old and the new row", () => {
  const selection = createSelection(1);
  const notified: number[] = [];
  for (const id of [1, 2, 3]) selection.subscribeRow(id, () => notified.push(id));
  selection.select(2);
  selection.select(2);
  assert.deepEqual(notified, [1, 2]);
});

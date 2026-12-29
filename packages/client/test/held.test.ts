import assert from "node:assert/strict";
import { test } from "node:test";

import { createHeld } from "../src/held.ts";
import { createValue } from "../src/value.ts";

function createHolder(ids: readonly number[]) {
  const value = createValue(ids);
  return {
    set: value.set,
    all: value.get,
    subscribe: value.subscribe,
    leave: (gone: ReadonlySet<number>) => value.set(value.get().filter((id) => !gone.has(id))),
  };
}

test("the Host is asked only about rows that it was not asked about yet", () => {
  let asked = 0;
  const held = createHeld(() => asked++);
  const [one, two] = [createHolder([]), createHolder([1])];
  held.hold(one);
  assert.equal(asked, 0);
  const release = held.hold(two);
  assert.equal(asked, 1);
  one.set([1, 2]);
  assert.equal(asked, 2);
  assert.deepEqual(held.take(), [1, 2]);
  assert.equal(held.hasNew(), false);

  held.leave([2, 9]);
  assert.deepEqual([one.all(), two.all()], [[1], [1]]);
  assert.equal(asked, 2);

  release();
  two.set([3]);
  assert.equal(asked, 2);
  assert.deepEqual(held.take(), [1]);
  one.set([1, 2]);
  assert.equal(asked, 3);
});

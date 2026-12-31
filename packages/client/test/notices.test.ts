import assert from "node:assert/strict";
import { test } from "node:test";

import { createValue, watchNotices, type Notice } from "../src/index.ts";

const notice = (number: number): Notice => ({ number, text: `${number}` });

function open(scriptId: string, first: readonly Notice[]) {
  const notices = createValue(first);
  const heard: unknown[] = [];
  const at = { projectId: "p", scriptId };
  const stop = watchNotices({ at, notices }, (text) => heard.push(text));
  return { notices, heard, stop };
}

test("each notice is told once, also when the Script is opened again", () => {
  const { notices, heard, stop } = open("a", [notice(1)]);
  notices.set([notice(1), notice(2)]);
  notices.set([notice(2), notice(3)]);
  assert.deepEqual(heard, ["1", "2", "3"]);
  stop();
  notices.set([notice(4)]);
  assert.deepEqual(open("a", notices.get()).heard, ["4"]);
  assert.deepEqual(open("a", notices.get()).heard, []);
  assert.deepEqual(open("b", notices.get()).heard, ["4"]);
});

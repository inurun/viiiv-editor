import assert from "node:assert/strict";
import { test } from "node:test";

import { createScript, createShows, type RowsMessage } from "../src/script.ts";

const at = { projectId: "default", scriptId: "default" };
const row = (id: number) => ({ id, kind: "line" as const, text: `${id}` });

type Sent = { type: string; seq: number; settled: number; held: number[]; action: object };

function start() {
  const sent: Sent[] = [];
  const shows = createShows();
  const script = createScript({
    at,
    client: "phone",
    send: (message) => sent.push(message as Sent),
    artifact: async () => new Uint8Array(),
    shows: () => shows,
  });
  script.open();
  let answered = 0;
  const load = (ids: number[], news: Partial<RowsMessage> = {}) =>
    script.receiveRows({
      type: "rows",
      at,
      shows: ++answered,
      ver: 1,
      start: 0,
      total: ids.length,
      ids,
      rows: ids.map(row),
      gone: [],
      ...news,
    });
  load([1, 2]);
  const reply = (seq: number, inserted?: number) =>
    script.receiveReply({
      type: "reply",
      client: "phone",
      seq,
      error: null,
      ...(inserted !== undefined && { inserted }),
    });
  return { script, sent, load, reply, ...script.workspace };
}

test("a request that the Host would hang up on is refused here, and the next ones go on", async () => {
  const { sent, script, reply, insert, slots, waiting, error } = start();
  const before = sent.length;
  // Three bytes each, so the number of characters alone would let it through.
  const large = "あ".repeat(400_000);
  assert.equal(await insert(1, "line", [large]), null);
  assert.match(error.get(), /分けて/);
  assert.deepEqual([sent.length, waiting.get(), script.isSettled()], [before, 0, true]);
  slots.input("text:1", large);
  await slots.commit("text:1");
  assert.equal(slots.get("text:1")?.state, "rejected");
  script.repeat();
  assert.equal(sent.length, before);

  const added = insert(1, "line", ["a", "b"]);
  assert.equal(error.get(), "");
  assert.deepEqual([sent.at(-1)!.seq, sent.at(-1)!.settled], [1, 0]);
  reply(1, 4);
  assert.equal(await added, 4);
});

test("what the screen refers to is told to the Host, and hears before the rows what is gone", () => {
  const { sent, load, hold, rows } = start();
  const heard: unknown[] = [];
  hold({
    all: () => [2, 9],
    subscribe: () => () => {},
    leave: (gone) => heard.push([[...gone], rows.view().ids]),
  });
  assert.deepEqual(sent.at(-1)!.held, [2, 9]);
  load([1], { gone: [2] });
  assert.deepEqual(heard, [[[2], [1, 2]]]);
  assert.deepEqual(rows.view().ids, [1]);
});

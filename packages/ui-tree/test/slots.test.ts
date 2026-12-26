import assert from "node:assert/strict";
import { test } from "node:test";

import { createSlots, type SlotValue } from "../src/index.ts";

function harness() {
  const sent: { value: SlotValue; accept: () => void; reject: (reason: string) => void }[] = [];
  const slots = createSlots(
    (_, value) =>
      new Promise((accept, reject) => sent.push({ value, accept: () => accept(), reject })),
  );
  return { slots, sent };
}

test("input is visible before anything is sent", () => {
  const { slots, sent } = harness();
  let notified = 0;
  slots.subscribe("k", () => notified++);
  slots.input("k", 1);
  slots.input("k", 2);
  assert.deepEqual(slots.get("k"), { state: "editing", value: 2 });
  assert.equal(notified, 2);
  assert.equal(sent.length, 0);
});

test("an accepted commit releases the slot", async () => {
  const { slots, sent } = harness();
  slots.input("k", 1);
  const done = slots.commit("k");
  assert.equal(slots.get("k")?.value, 1);
  sent[0]!.accept();
  await done;
  assert.equal(slots.get("k"), undefined);
});

test("a rejected value stays with its reason until discarded", async () => {
  const { slots, sent } = harness();
  slots.input("k", "x");
  const done = slots.commit("k");
  sent[0]!.reject("conflict");
  await done;
  assert.deepEqual(slots.get("k"), { state: "rejected", value: "x", reason: "conflict" });
  slots.discard("k");
  assert.equal(slots.get("k"), undefined);
});

test("input during a round trip is kept and sent after it", async () => {
  const { slots, sent } = harness();
  slots.input("k", 1);
  const first = slots.commit("k");
  slots.input("k", 2);
  await slots.commit("k");
  assert.equal(sent.length, 1);
  sent[0]!.accept();
  await new Promise(setImmediate);
  assert.equal(slots.get("k")?.value, 2);
  assert.equal(sent[1]?.value, 2);
  sent[1]!.accept();
  await first;
  assert.equal(slots.get("k"), undefined);
});

test("uncommitted input survives an earlier accept", async () => {
  const { slots, sent } = harness();
  slots.input("k", 1);
  const done = slots.commit("k");
  slots.input("k", 2);
  sent[0]!.accept();
  await done;
  assert.equal(sent.length, 1);
  assert.equal(slots.get("k")?.value, 2);
});

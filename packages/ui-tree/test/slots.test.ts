import assert from "node:assert/strict";
import { test } from "node:test";

import { createSlots, slotValue, toggled, type SlotValue } from "../src/index.ts";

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

test("a rejection sends the value confirmed during the round trip", async () => {
  const { slots, sent } = harness();
  slots.input("k", "");
  const first = slots.commit("k");
  slots.input("k", "ok");
  await slots.commit("k");
  sent[0]!.reject("empty");
  await new Promise(setImmediate);
  assert.deepEqual(slots.get("k"), { state: "editing", value: "ok" });
  assert.equal(sent[1]?.value, "ok");
  sent[1]!.accept();
  await first;
  assert.equal(slots.get("k"), undefined);
});

test("a rejection leaves newer unconfirmed input committable", async () => {
  const { slots, sent } = harness();
  slots.input("k", 1);
  const first = slots.commit("k");
  slots.input("k", 2);
  sent[0]!.reject("conflict");
  await first;
  assert.deepEqual(slots.get("k"), { state: "editing", value: 2 });
  void slots.commit("k");
  assert.equal(sent[1]?.value, 2);
});

test("a null slot shows the fallback", () => {
  const { slots } = harness();
  assert.equal(slotValue(slots.get("k"), 2, 1), 2);
  slots.input("k", null);
  assert.equal(slotValue(slots.get("k"), 2, 1), 1);
});

test("a press on an option turns it on or off", () => {
  const options = ["a", "b", "c"].map((value) => ({ value, label: value }));
  const node = {
    kind: "toggle-group",
    id: "",
    parent: null,
    slot: "",
    label: "",
    options,
  } as const;
  const one = { ...node, options, values: [], isMultiple: false };
  const many = { ...one, isMultiple: true };
  assert.deepEqual(toggled(one, ["a"], "b"), ["b"]);
  assert.deepEqual(toggled(many, ["c"], "b"), ["b", "c"]);
  assert.deepEqual(toggled(many, ["b", "c"], "c"), ["b"]);
  assert.equal(toggled(one, ["a"], "a"), null);
});

test("all that is being typed is sent, and waited for with what was sent before", async () => {
  const { slots, sent } = harness();
  slots.input("a", 1);
  void slots.commit("a");
  slots.input("a", 2);
  slots.input("b", "x");
  let isDone: boolean | null = null;
  const all = slots.commitAll().then((done) => (isDone = done));
  assert.deepEqual(
    sent.map(({ value }) => value),
    [1, "x"],
  );
  sent[0]!.accept();
  sent[1]!.accept();
  await new Promise(setImmediate);
  assert.equal(isDone, null);
  assert.equal(sent[2]?.value, 2);
  sent[2]!.accept();
  await all;
  assert.equal(isDone, true);
});

test("a value that is refused is told, but not again for the next ones", async () => {
  const { slots, sent } = harness();
  slots.input("a", 1);
  const refused = slots.commitAll();
  sent[0]!.reject("conflict");
  assert.equal(await refused, false);
  assert.equal(await slots.commitAll(), true);
});

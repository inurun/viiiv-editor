import assert from "node:assert/strict";
import { test } from "node:test";

import { englishOf } from "@viiiv/i18n";
import { NO_REVIEW } from "@viiiv/client";

import { createScript, createShows, type Question, type RowsMessage } from "../src/script.ts";

const at = { projectId: "default", scriptId: "default" };
const row = (id: number) => ({ id, kind: "line" as const, text: `${id}` });

type Sent = {
  type: string;
  seq: number;
  settled: number;
  held: number[];
  base: number;
  action: object;
};

function start() {
  const sent: Sent[] = [];
  const asked: Question[] = [];
  const answers: Partial<Record<Question["type"], unknown>> = {};
  const shows = createShows();
  const script = createScript({
    at,
    client: "phone",
    send: (message) => sent.push(message as Sent),
    artifact: async () => new Uint8Array(),
    search: async (where, query) => ({
      ver: 5,
      matches: [{ index: 7, id: 8, text: `${query} in ${where.scriptId}` }],
    }),
    async ask<T>(about: Question) {
      asked.push(about);
      return answers[about.type] as T;
    },
    speaker: {
      startSound: () => ({
        isDone: Promise.resolve(true),
        isStarted: Promise.resolve(),
        ms: () => 0,
        stop: () => {},
      }),
      onNothing: () => {},
    },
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
      canUndo: false,
      canRedo: false,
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
  return { script, sent, asked, answers, load, reply, ...script.workspace };
}

test("a request that the Host would hang up on is refused here, and the next ones go on", async () => {
  const { sent, script, reply, insert, slots, waiting, error } = start();
  const before = sent.length;
  // Three bytes each, so the number of characters alone would let it through.
  const large = "あ".repeat(400_000);
  assert.equal(await insert(1, "line", [large]), null);
  assert.match(englishOf(error.get()), /smaller parts/);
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

test("several rows are changed by one request, and their texts are told only if all are here", async () => {
  const {
    sent,
    asked,
    answers,
    load,
    reply,
    duplicate,
    merge,
    move,
    setSlots,
    insert,
    texts,
    error,
    history,
  } = start();
  const where = { surface: "line-form", plugin: "p", slot: "speaker" } as const;
  const done = [
    insert(0, "line", ["a"], 2),
    duplicate([1]),
    merge([1, 2]),
    setSlots(where, [1, 2], ["x"]),
    move([2], 0),
  ];
  assert.deepEqual(
    sent.slice(-5).map(({ action }) => action),
    [
      { type: "insert", after: 0, kind: "line", texts: ["a"], like: 2 },
      { type: "duplicate", rows: [1] },
      { type: "merge", rows: [1, 2] },
      { ...where, type: "setSlots", rows: [1, 2], value: ["x"] },
      { type: "move", rows: [2], after: 0 },
    ],
  );
  reply(1, 3);
  for (const seq of [2, 3, 4, 5]) reply(seq);
  assert.deepEqual(await Promise.all(done), [3, true, true, true, true]);
  load([1, 2], { canUndo: true });
  assert.deepEqual(history.get(), { canUndo: true, canRedo: false });
  assert.deepEqual(await texts([2, 1]), ["1", "2"]);
  assert.equal(error.get(), "");
  answers.texts = ["1", "9"];
  assert.deepEqual(await texts([1, 9]), ["1", "9"]);
  assert.deepEqual(asked.at(-1), { type: "texts", at, rows: [1, 9] });
});

test("the Host tells of the voices only while somebody hears, and the voices come after what is typed", async () => {
  const host = start();
  const { sent, asked, script, load, reply, watchVoices, voices, slots, updateVoices } = host;
  const hears = () => (sent.at(-1) as object as { hears: boolean }).hears;
  assert.equal(hears(), false);
  const stop = watchVoices();
  assert.equal(hears(), true);
  const heard = { missing: 1, making: null, failed: null, lengthMs: 900 };
  script.receiveVoices({ type: "voices", at, voices: heard });
  assert.equal(voices.get(), heard);
  const last = { number: 1, file: "a", state: "running", done: 0, total: 1, percent: 0 } as const;
  load([1, 2], { export: last });
  load([1, 2], { export: last });
  assert.equal(host.exporting.get(), last);
  assert.deepEqual(host.notices.get(), [], "an older Host does not tell of them");
  const notices = [{ number: 1, text: "changed" }];
  load([1, 2], { notices });
  assert.equal(host.notices.get(), notices);

  slots.input("text:1", "typed");
  const updated = updateVoices();
  assert.deepEqual(asked, []);
  reply(1);
  await updated;
  assert.deepEqual(asked, [{ type: "updateVoices", at, client: "phone" }]);
  stop();
  load([1, 2]);
  assert.equal(hears(), false);
});

test("the playback asks for one line after the other and tells the Timeline where it is", async () => {
  const { sent, asked, answers, script, playback, watchVoices, voices } = start();
  watchVoices();
  await Promise.resolve();
  const view = { surface: "bottom-panel", row: null } as const;
  const slider = { kind: "slider", id: "p", parent: null, slot: "position", value: 700 };
  const tree = [{ ...slider, fallback: 0, min: 0, max: 900 }] as object as [];
  const plugin = { plugin: "t", tree, error: null, isStopped: false, isBusy: false };
  script.receivePanel({
    type: "panel",
    at,
    view,
    panel: { ver: 1, view, row: null, plugins: [plugin] },
  });
  assert.equal(playback.position.get(), 700);
  answers.heard = { lengthMs: 900, line: null };
  playback.playFrom(2);
  await new Promise((resolve) => setTimeout(resolve));
  assert.deepEqual(asked, [{ type: "heard", at, row: 2, ms: 0 }]);
  assert.equal(playback.isPlaying.get(), false);
  playback.stop();
  assert.deepEqual(sent.at(-1)!.action, {
    type: "setSlot",
    plugin: "t",
    view,
    slot: "position",
    value: 0,
  });
  assert.equal(voices.get(), null);
});

test("the list of notes is asked for with the rows, and what is chosen in it is sent once", async () => {
  const { sent, script, load, reply, review, notes, showNotes, accept, dismiss, stopCheck } =
    start();
  const query = { kind: "suggestion", category: null, start: 0, count: 100 } as const;
  const release = showNotes(query);
  assert.deepEqual((sent.at(-1) as object as { notes: object }).notes, query);
  const page = { start: 0, total: 0, last: 4, categories: [], notes: [] };
  script.receiveNotes({ type: "notes", at, query, page });
  load([1, 2], { review: { issues: 0, suggestions: 3, checks: [] } });
  assert.deepEqual(notes.get(), { ...page, query });
  assert.equal(review.get().suggestions, 3);
  load([1, 2]);
  assert.deepEqual(review.get(), NO_REVIEW);

  const all = { type: "all", kind: "suggestion", category: null, last: 4 } as const;
  const one = { type: "one", row: 1, id: 2 } as const;
  const done = [accept(all), dismiss(one)];
  stopCheck("p");
  assert.deepEqual(
    sent.slice(-3).map(({ action }) => action),
    [
      { type: "accept", chosen: all },
      { type: "dismiss", chosen: one },
      { type: "stopCheck", plugin: "p" },
    ],
  );
  for (const seq of [1, 2, 3]) reply(seq);
  assert.deepEqual(await Promise.all(done), [true, true]);

  const next = showNotes({ ...query, start: 100 });
  const count = sent.length;
  release();
  assert.equal(sent.length, count);
  load([1, 2]);
  next();
  assert.equal("notes" in sent.at(-1)!, false);
  // One that was on its way.
  script.receiveNotes({ type: "notes", at, query, page });
  assert.equal(notes.get(), null);
});

test("text is looked for without a change, and replaced by one request", async () => {
  const { sent, reply, search, replace } = start();
  const count = sent.length;
  assert.deepEqual(await search("a"), [{ index: 7, id: 8, text: "a in default" }]);
  assert.equal(sent.length, count);
  const done = replace("a", "b");
  assert.deepEqual(sent.at(-1)!.action, { type: "replace", query: "a", replacement: "b" });
  reply(1);
  assert.equal(await done, true);
});

test("what was found counts as seen, but only for the rows that are not loaded", async () => {
  const { sent, reply, search, replace, slots } = start();
  void replace("a", "b");
  assert.equal(sent.at(-1)!.base, 1);
  reply(1);
  await search("a");
  void replace("a", "b");
  assert.equal(sent.at(-1)!.base, 5);
  reply(2);
  for (const [seq, id, base] of [
    [3, 8, 5],
    [4, 1, 1],
  ] as const) {
    slots.input(`text:${id}`, "mine");
    void slots.commit(`text:${id}`);
    assert.equal(sent.at(-1)!.base, base);
    reply(seq);
  }
});

const isTooLarge = (reason: unknown) => /too large to send/.test(englishOf(reason as string));

test("the whole Script is taken as one text, with what is typed, and put back by one request", async () => {
  const { sent, asked, answers, reply, slots, error, waiting, ...own } = start();
  answers.scriptText = { ver: 7, text: { en: "Ann: 1\n2", ja: "アン: 1\n2" } };
  answers.previewText = { plan: null, errors: [{ line: 2, reason: "why" }] };
  slots.input("text:1", "typed");
  const found = own.scriptText();
  assert.deepEqual(sent.at(-1)!.action, { type: "setText", row: 1, text: "typed" });
  assert.deepEqual(asked, []);
  reply(1);
  assert.equal((await found).ver, 7);
  assert.deepEqual(await own.previewText("x", 7), answers.previewText);
  assert.deepEqual(asked, [
    { type: "scriptText", at },
    { type: "previewText", at, text: "x", base: 7 },
  ]);
  const applied = own.applyText("x", 7);
  const { base, action } = sent.at(-1)!;
  assert.deepEqual([base, action], [7, { type: "applyText", text: "x" }]);
  reply(2);
  await applied;

  const before = [sent.length, asked.length];
  const large = "あ".repeat(400_000);
  await assert.rejects(own.previewText(large, 7), isTooLarge);
  await assert.rejects(own.applyText(large, 7), isTooLarge);
  answers.scriptText = { ver: 7, text: large };
  await assert.rejects(own.scriptText(), isTooLarge);
  assert.deepEqual([sent.length, asked.length], [before[0], before[1]! + 1]);
  assert.deepEqual([waiting.get(), error.get()], [0, ""]);
});

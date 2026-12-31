import assert from "node:assert/strict";
import { test } from "node:test";

import { wordsOf, type Text } from "@viiiv/i18n";

import {
  isBlank,
  isPositionSlot,
  panelIn,
  pluginSlot,
  rowOfNode,
  slotTarget,
  timeSlot,
  type Panel,
  type SurfaceView,
} from "../src/panel.ts";
import { changeTime, describeTime, formatClock, formatTime, parseTime } from "../src/time.ts";

test("the key of a slot leads back to where it is", () => {
  const views: SurfaceView[] = [
    { surface: "inspector", row: 3 },
    { surface: "bottom-panel", row: null },
  ];
  for (const view of views) {
    const target = { type: "plugin", view, plugin: "a.b", slot: "start:3\n" };
    assert.deepEqual(slotTarget(pluginSlot(view, "a.b", "start:3\n")), target);
  }
  assert.deepEqual(slotTarget("text:3"), { type: "text", row: 3 });
  assert.deepEqual(slotTarget(timeSlot(3, "endMs")), { type: "time", row: 3, end: "endMs" });
  assert.throws(() => slotTarget("text:"));
});

test("what is typed as a time is read back as it is shown", () => {
  for (const ms of [0, 5, 59_999, 60_000, 3_600_000]) assert.equal(parseTime(formatTime(ms)), ms);
  assert.equal(parseTime(" 1.5 "), 1_500);
  assert.equal(parseTime("1:02:03.4"), 3_723_400);
  assert.equal(parseTime(" "), undefined);
  for (const text of ["a", "-1", "1:", "1:2:3:4", "99999999"]) {
    assert.throws(() => parseTime(text), { en: /Enter a time|too long/, ja: /時刻/ }, text);
  }
});

test("one end of a time changes next to what waits for the other", () => {
  const time = { startMs: 1_000, endMs: 2_000 };
  assert.deepEqual(changeTime(time, { endMs: "3" }), { startMs: 1_000, endMs: 3_000 });
  assert.deepEqual(changeTime(time, { startMs: "", endMs: "3" }), { endMs: 3_000 });
  assert.deepEqual(changeTime(undefined, { startMs: "" }), {});
  assert.throws(() => changeTime(time, { startMs: "3" }), { en: /The end/, ja: /終了/ });
});

test("a time is shown even if one end is missing", () => {
  assert.equal(describeTime({ startMs: 59_999, endMs: 3_600_000 }), "0:59.999–60:00.000");
  assert.equal(describeTime({ endMs: 5 }), "–0:00.005");
});

test("a clock is as wide for every time of less than ten minutes", () => {
  const shown = [0, 6_249, 59_999, 77_000, 754_300].map(formatClock);
  assert.deepEqual(shown, ["0:00.0", "0:06.2", "0:59.9", "1:17.0", "12:34.3"]);
});

test("only the position of a Timeline is where the Script is played", () => {
  const timeline: SurfaceView = { surface: "bottom-panel", row: null };
  assert.equal(isPositionSlot(pluginSlot(timeline, "viiiv.timeline", "position")), true);
  assert.equal(isPositionSlot(pluginSlot(timeline, "viiiv.timeline", "zoom:position")), false);
  const inspector: SurfaceView = { surface: "inspector", row: 3 };
  assert.equal(isPositionSlot(pluginSlot(inspector, "viiiv.timeline", "position")), false);
});

test("a node of a Timeline tells its row", () => {
  assert.deepEqual(["row:12", "row:", "arrow:1", "row:1:start"].map(rowOfNode), [
    12,
    null,
    null,
    null,
  ]);
});

const play: Text = { en: "Play", ja: "再生" };
const panel: Panel<Text> = {
  ver: 1,
  view: { surface: "inspector", row: 1 },
  row: null,
  plugins: [
    {
      plugin: "a.b",
      tree: [
        { id: "root", parent: null, kind: "stack", direction: "row" },
        { id: "text", parent: "root", kind: "text", text: { en: "Only English" } },
        { id: "play", parent: "root", kind: "button", action: "play", label: play },
        {
          id: "voice",
          parent: "root",
          kind: "select",
          slot: "voice",
          value: null,
          options: [{ value: "1", label: play }],
        },
        {
          id: "name",
          parent: "root",
          kind: "text-field",
          slot: "name",
          label: play,
          value: "Play",
          placeholder: play,
          isMultiline: false,
        },
        {
          id: "usual-name",
          parent: "root",
          kind: "text-field",
          slot: "usual-name",
          label: play,
          value: play,
          placeholder: play,
          isMultiline: false,
        },
      ],
      error: { en: "It failed", ja: "失敗しました" },
      isStopped: false,
      isBusy: false,
    },
  ],
};

test("two people see the same panel in their own languages", () => {
  const [en, ja] = [wordsOf("en"), wordsOf("ja")].map((t) => panelIn(t, panel).plugins[0]!);
  assert.equal(en!.error, "It failed");
  assert.equal(ja!.error, "失敗しました");
  const labelsOf = (nodes: typeof en) =>
    nodes!.tree!.flatMap((node) => {
      if (node.kind === "text") return [node.text];
      if (node.kind === "select") return node.options.map(({ label }) => label);
      if (node.kind === "text-field") return [node.label, node.placeholder, node.value];
      return node.kind === "button" ? [node.label] : [];
    });
  assert.deepEqual(labelsOf(en), ["Only English", ...Array(8).fill("Play")]);
  // What a person has typed is nobody's to translate.
  assert.deepEqual(labelsOf(ja), [
    "Only English",
    "再生",
    "再生",
    "再生",
    "再生",
    "Play",
    "再生",
    "再生",
    "再生",
  ]);
});

test("a panel is written once for each language that it is shown in", () => {
  const [en, ja] = [wordsOf("en"), wordsOf("ja")];
  const first = panelIn(ja, panel);
  assert.equal(panelIn(ja, panel), first);
  assert.notEqual(panelIn(en, panel), first);
  assert.notEqual(panelIn(ja, { ...panel }), first);
});

test("a plugin that shows only empty stacks is blank, unless it failed", () => {
  const root = { id: "root", parent: null, kind: "stack", direction: "column" } as const;
  const text = { id: "text", parent: "root", kind: "text", text: "a" } as const;
  const shown = { plugin: "a", tree: [root], error: null, isStopped: false, isBusy: false };
  assert.equal(isBlank(shown), true);
  assert.equal(isBlank({ ...shown, tree: [root, text] }), false);
  assert.equal(isBlank({ ...shown, tree: null }), false);
  assert.equal(isBlank({ ...shown, error: "failed" }), false);
});

import assert from "node:assert/strict";
import { test } from "node:test";

import {
  isPositionSlot,
  pluginSlot,
  rowOfNode,
  slotTarget,
  timeSlot,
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
    assert.throws(() => parseTime(text), /Enter a time|too long/, text);
  }
});

test("one end of a time changes next to what waits for the other", () => {
  const time = { startMs: 1_000, endMs: 2_000 };
  assert.deepEqual(changeTime(time, { endMs: "3" }), { startMs: 1_000, endMs: 3_000 });
  assert.deepEqual(changeTime(time, { startMs: "", endMs: "3" }), { endMs: 3_000 });
  assert.deepEqual(changeTime(undefined, { startMs: "" }), {});
  assert.throws(() => changeTime(time, { startMs: "3" }), /The end/);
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

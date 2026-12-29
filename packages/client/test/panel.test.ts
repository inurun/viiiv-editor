import assert from "node:assert/strict";
import { test } from "node:test";

import { pluginSlot, slotTarget, surfacesFor, type SurfaceView } from "../src/panel.ts";
import { describeTime } from "../src/time.ts";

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
  assert.throws(() => slotTarget("text:"));
});

test("a guest is offered no surface that the Host keeps for owners", () => {
  const hidden = surfacesFor(true).filter((surface) => !surfacesFor(false).includes(surface));
  assert.deepEqual(hidden, ["settings-page", "plugin-page"]);
});

test("a time is shown even if one end is missing", () => {
  assert.equal(describeTime({ startMs: 59_999, endMs: 3_600_000 }), "0:59.999–60:00.000");
  assert.equal(describeTime({ endMs: 5 }), "–0:00.005");
});

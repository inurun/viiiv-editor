import assert from "node:assert/strict";
import { test } from "node:test";

import { FRAMES_PER_SECOND, MAX_FRAME_BURST } from "../src/limits.ts";
import { Meter } from "../src/meter.ts";

test("a burst passes at once, and then only what a second gives back", ({ mock }) => {
  mock.timers.enable({ apis: ["Date"] });
  const meter = new Meter();
  const passed = () => {
    let count = 0;
    while (meter.take()) count++;
    return count;
  };
  assert.equal(passed(), MAX_FRAME_BURST);
  mock.timers.tick(1_000);
  assert.equal(passed(), FRAMES_PER_SECOND);
  mock.timers.tick(3_600_000);
  assert.equal(passed(), MAX_FRAME_BURST, "a long silence saves up no more");
});

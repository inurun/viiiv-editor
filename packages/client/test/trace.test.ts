import assert from "node:assert/strict";
import { test } from "node:test";

import { createSlots } from "@viiiv/ui-tree";

import { createLogger, type LogLevel } from "../src/log.ts";
import { createTracer, installTracer } from "../src/trace.ts";

function setup(capacity?: number) {
  let time = 0;
  const warnings: string[] = [];
  const frames: (() => void)[] = [];
  const tracer = createTracer({
    capacity,
    now: () => time,
    schedule: (done) => frames.push(done),
    logger: createLogger({ dev: true, sink: (level, message) => warnings.push(level + message) }),
  });
  const record = (ms: number, name: "select" | "host.row" = "select") => {
    const end = tracer.start(name);
    time += ms;
    end();
  };
  return { tracer, warnings, frames, record, advance: (ms: number) => (time += ms) };
}

test("the ring keeps the newest entries in order", () => {
  const { tracer, record } = setup(3);
  for (const ms of [1, 2, 3, 4, 5]) record(ms);
  assert.deepEqual(
    tracer.entries().map((entry) => entry.ms),
    [3, 4, 5],
  );
  tracer.clear();
  assert.deepEqual([tracer.entries(), tracer.summary()], [[], {}]);
});

test("summary reports nearest-rank percentiles per name", () => {
  const { tracer, record } = setup();
  for (let ms = 100; ms >= 1; ms--) record(ms);
  record(7, "host.row");
  assert.deepEqual(tracer.summary(), {
    select: { count: 100, p50: 50, p95: 95, p99: 99, max: 100 },
    "host.row": { count: 1, p50: 7, p95: 7, p99: 7, max: 7 },
  });
});

test("only durations over the limit are warned", () => {
  const { warnings, record } = setup();
  record(33);
  record(100, "host.row");
  assert.deepEqual(warnings, []);
  record(34);
  record(101, "host.row");
  assert.equal(warnings.length, 2);
  assert.match(warnings[0]!, /^warn\[trace\] select 34\.0ms/);
});

test("slot input is timed until the scheduled frame and records no value", () => {
  const { tracer, frames, advance } = setup();
  const slots = tracer.slots(createSlots(async () => {}));
  slots.input("text:1", "secret line");
  assert.equal(slots.get("text:1")?.value, "secret line");
  advance(5);
  frames.forEach((done) => done());
  assert.equal(tracer.entries()[0]!.ms, 5);
  assert.equal(JSON.stringify(tracer.entries()).includes("secret"), false);
});

test("latency added on purpose is not warned about", async () => {
  const { tracer, warnings, advance } = setup();
  const commit = (ms: number) =>
    tracer.measure("host.commit", async () => void advance(ms), { delayMs: 200 });
  await commit(300);
  assert.deepEqual(warnings, []);
  await commit(301);
  assert.equal(warnings.length, 1);
});

test("a frame pending across a visibility change is not recorded", () => {
  const { tracer, frames } = setup();
  tracer.frame("select");
  tracer.discardFrames();
  tracer.frame("select");
  frames.forEach((done) => done());
  assert.equal(tracer.entries().length, 1);
});

test("a failed request is recorded and rethrown", async () => {
  const { tracer } = setup();
  await assert.rejects(tracer.measure("host.open", () => Promise.reject(new Error("no"))));
  assert.deepEqual(tracer.entries()[0]!.meta, { ok: false });
});

test("installing publishes the tracer on the global", () => {
  const tracer = installTracer();
  assert.equal((globalThis as { __VIIIV_TRACE__?: unknown }).__VIIIV_TRACE__, tracer);
});

test("debug and info reach the sink only in development", () => {
  const levels: LogLevel[] = [];
  for (const dev of [false, true]) {
    const logger = createLogger({ dev, sink: (level) => levels.push(level) });
    for (const level of ["debug", "info", "warn", "error"] as const) logger[level]("message");
  }
  assert.deepEqual(levels, ["warn", "error", "debug", "info", "warn", "error"]);
});

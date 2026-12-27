import type { Slots } from "@viiiv/ui-tree";

import { createLogger, type Logger } from "./log.ts";

declare function requestAnimationFrame(callback: () => void): unknown;

export type TraceName = "select" | `input.${string}` | `host.${string}`;
// No string values, so user data such as Script text cannot be recorded.
export type TraceMeta = Record<string, number | boolean>;
export type TraceEntry = { name: TraceName; ms: number; at: number; meta?: TraceMeta };
export type TraceStats = { count: number; p50: number; p95: number; p99: number; max: number };

// A UI measurement includes up to one frame of waiting for vsync, so two frames mean a missed one.
const UI_LIMIT_MS = 2000 / 60;
const HOST_LIMIT_MS = 100;

// The timer scheduled inside the frame callback runs after that frame is painted.
const afterPaint = (done: () => void) => requestAnimationFrame(() => setTimeout(done));

export function createTracer({
  capacity = 500,
  now = () => performance.now(),
  schedule = afterPaint,
  logger = createLogger({ dev: true }),
}: {
  capacity?: number;
  now?: () => number;
  schedule?: (done: () => void) => unknown;
  logger?: Logger;
} = {}) {
  let ring: TraceEntry[] = [];
  let next = 0;
  let discards = 0;

  function start(name: TraceName, delayMs = 0) {
    const from = now();
    return (meta?: TraceMeta) => {
      const ms = now() - from;
      ring[next] = { name, ms, at: Date.now(), ...(meta && { meta }) };
      next = (next + 1) % capacity;
      const limit = delayMs + (name.startsWith("host.") ? HOST_LIMIT_MS : UI_LIMIT_MS);
      if (ms > limit) logger.warn(`[trace] ${name} ${ms.toFixed(1)}ms > ${limit.toFixed(1)}ms`);
    };
  }

  function frame(name: TraceName) {
    const end = start(name);
    const discarded = discards;
    schedule(() => {
      if (discarded === discards) end();
    });
  }

  // delayMs is latency added on purpose, such as by a mock, and is not warned about.
  async function measure<T>(name: TraceName, run: () => Promise<T>, { delayMs = 0 } = {}) {
    const end = start(name, delayMs);
    let ok = false;
    try {
      const result = await run();
      ok = true;
      return result;
    } finally {
      end({ ok });
    }
  }

  const entries = () => [...ring.slice(next), ...ring.slice(0, next)];

  function summary() {
    const durations = new Map<TraceName, number[]>();
    for (const { name, ms } of ring) {
      const list = durations.get(name);
      if (list) list.push(ms);
      else durations.set(name, [ms]);
    }
    const stats: Partial<Record<TraceName, TraceStats>> = {};
    for (const [name, list] of durations) {
      list.sort((a, b) => a - b);
      const rank = (percent: number) => list[Math.ceil((percent * list.length) / 100) - 1]!;
      stats[name] = {
        count: list.length,
        p50: rank(50),
        p95: rank(95),
        p99: rank(99),
        max: rank(100),
      };
    }
    return stats;
  }

  return {
    start,
    frame,
    measure,
    // Frames stop while the app is hidden, so measurements pending across a change are meaningless.
    discardFrames() {
      discards++;
    },
    slots: (slots: Slots): Slots => ({
      ...slots,
      input(key, value) {
        frame(`input.${key.split(":")[0]}`);
        slots.input(key, value);
      },
    }),
    entries,
    summary,
    clear() {
      ring = [];
      next = 0;
    },
  };
}

export type Tracer = ReturnType<typeof createTracer>;

export function installTracer(): Tracer {
  const tracer = createTracer();
  (globalThis as { __VIIIV_TRACE__?: Tracer }).__VIIIV_TRACE__ = tracer;
  return tracer;
}

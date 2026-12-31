import {
  createPlayback,
  createValue,
  NO_REVIEW,
  type CheckView,
  type ExportView,
  type HeardLine,
  type Review,
  type Voices,
} from "@viiiv/client";
import { everywhere } from "@viiiv/i18n";
import type { UiNode } from "@viiiv/ui-tree";

import { speaker } from "./player";

const STEP_MS = 200;
const STEPS = 5;
const LINE_MS = 2_000;
const TIMED_LINES = 20;
const EXPORT = "export";
const FIRST_MISSING = 3;
const FAILED_AT = 39;

// What takes a while in the Script of the mock: playing, making voices, exports and checks.
export function createJobs({
  ids,
  refresh,
}: {
  ids: () => readonly number[];
  refresh: () => void;
}) {
  const exporting = createValue<ExportView | null | undefined>(null);
  const review = createValue<Review>(NO_REVIEW);
  const voices = createValue<Voices | null>({
    missing: FIRST_MISSING,
    making: null,
    failed: null,
    lengthMs: 0,
  });
  let ms = 0;
  let making: ReturnType<typeof setTimeout> | undefined;
  let checking: ReturnType<typeof setTimeout> | undefined;

  const lengthMs = () => ids().length * LINE_MS;

  function lineAt(index: number): HeardLine | null {
    const row = ids()[index];
    if (row === undefined) return null;
    const startMs = index * LINE_MS;
    return { row, index, startMs, endMs: startMs + LINE_MS, voice: null };
  }

  const playback = createPlayback({
    ...speaker,
    heard: async (row, from) => ({
      lengthMs: lengthMs(),
      line: lineAt(row === null ? Math.floor(from / LINE_MS) : ids().indexOf(row)),
    }),
    load: async () => new Uint8Array(),
    async save(at) {
      ms = at;
      refresh();
    },
    report: () => {},
  });

  const setVoices = (next: Partial<Voices>) =>
    voices.set({ ...voices.get()!, ...next, lengthMs: lengthMs() });

  function makeVoices(done: number, total: number) {
    if (done < total) {
      setVoices({ making: { done, total } });
      making = setTimeout(() => makeVoices(done + 1, total), STEP_MS);
      return;
    }
    // One of the first ones fails, so that a person can try it again.
    const row = total === FIRST_MISSING ? ids()[FAILED_AT] : undefined;
    const reason = everywhere((t) => t.mobile.mockSilent);
    const failed = row === undefined ? null : { count: 1, row, index: FAILED_AT, reason };
    setVoices({ making: null, missing: failed ? 1 : 0, failed });
  }

  function stepExport(number: number, step: number) {
    // The first one fails, so that a person can try it again.
    const isFailed = number === 1 && step === STEPS - 1;
    const total = ids().length;
    const state = isFailed ? "failed" : step === STEPS ? "done" : "running";
    exporting.set({
      number,
      file: "mock.wav",
      action: EXPORT,
      state,
      done: Math.round((total * step) / STEPS),
      total,
      percent: Math.round((100 * step) / STEPS),
      ...(state !== "running" && { atMs: Date.now() }),
    });
    refresh();
    if (state === "running") setTimeout(() => stepExport(number, step + 1), STEP_MS);
  }

  function setCheck(state: CheckView["state"], step: number) {
    const total = ids().length;
    const done = Math.round((total * step) / STEPS);
    const title = everywhere((t) => t.surfaces["review-panel"]);
    const check = { number: 1, plugin: "mock-check", title, state, done, total, skipped: [] };
    review.set({ ...review.get(), checks: [check] });
  }

  function stepCheck(step: number) {
    setCheck(step === STEPS ? "done" : "running", step);
    if (step < STEPS) checking = setTimeout(() => stepCheck(step + 1), STEP_MS);
  }

  return {
    exporting,
    notices: createValue([]),
    review,
    voices,
    playback,
    watchVoices() {
      setVoices({});
      return () => {};
    },
    async updateVoices() {
      const { missing, making: now } = voices.get()!;
      if (missing > 0 && !now) makeVoices(0, missing);
    },
    stopVoices() {
      clearTimeout(making);
      setVoices({ making: null });
    },
    startExport: () => stepExport((exporting.get()?.number ?? 0) + 1, 0),
    startCheck() {
      clearTimeout(checking);
      stepCheck(0);
    },
    stopCheck() {
      clearTimeout(checking);
      if (review.get().checks[0]?.state === "running") setCheck("stopped", 1);
    },
    timeline: (): UiNode[] => [
      { id: "root", parent: null, kind: "stack", direction: "column" },
      {
        id: "position",
        parent: "root",
        kind: "slider",
        slot: "position",
        min: 0,
        max: lengthMs(),
        value: ms,
        fallback: 0,
      },
      ...ids()
        .slice(0, TIMED_LINES)
        .flatMap((id, index): UiNode[] => [
          { id: `row:${id}`, parent: "root", kind: "stack", direction: "row" },
          { id: `at:${id}`, parent: `row:${id}`, kind: "text", text: `${index + 1}` },
        ]),
    ],
  };
}

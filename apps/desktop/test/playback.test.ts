import { beforeEach, expect, test, vi } from "vitest";

import { play, startSound } from "../src/player";
import { createPlayback, withPosition, type HeardLine } from "@viiiv/client";
import { createSlots } from "@viiiv/ui-tree";

// The sounds that are heard now, by their size.
const heard = new Set<FakeAudio>();

class FakeAudio extends EventTarget {
  currentTime = 0;
  readonly url: string;

  constructor(url: string) {
    super();
    this.url = url;
  }

  play() {
    heard.add(this);
    return Promise.resolve();
  }

  pause() {
    heard.delete(this);
  }
}

const sounding = () => [...heard].map(({ url, currentTime }) => `${url}@${currentTime}`);
const finish = async () => {
  for (const audio of heard) audio.dispatchEvent(new Event("ended"));
  await pass();
};
const pass = (ms = 0) => vi.advanceTimersByTimeAsync(ms);

const spoken = (row: number, startMs: number, endMs: number): HeardLine => ({
  row,
  index: row,
  startMs,
  endMs,
  voice: { plugin: "voice", artifact: `${row}.wav` },
});

function start(lines: HeardLine[]) {
  const calls = {
    save: vi.fn(async () => {}),
    report: vi.fn(),
    onNothing: vi.fn(),
    load: vi.fn(async ({ artifact }: { artifact: string }) => {
      return new Uint8Array(Number.parseInt(artifact, 10));
    }),
  };
  const playback = createPlayback({
    ...calls,
    startSound,
    heard: async (row, ms) => {
      // As the Host does.
      if (!Number.isInteger(ms)) throw new Error(`invalid ${ms}`);
      const isNext = (line: HeardLine) => (row === null ? line.endMs > ms : line.row >= row);
      return { lengthMs: lines.at(-1)?.endMs ?? 0, line: lines.find(isNext) ?? null };
    },
  });
  return { ...calls, playback, lines };
}

beforeEach(() => {
  vi.useFakeTimers();
  heard.clear();
  vi.stubGlobal("Audio", FakeAudio);
  vi.spyOn(URL, "createObjectURL").mockImplementation((blob) => `${(blob as Blob).size}`);
  vi.spyOn(URL, "revokeObjectURL").mockImplementation(() => {});
});

test("lines are heard one after the other, with the silence between them", async () => {
  const silent = { ...spoken(2, 1_300, 2_300), voice: null };
  const { playback, save } = start([spoken(1, 0, 1_000), silent, spoken(3, 2_300, 3_000)]);
  playback.play();
  await pass();
  expect(sounding()).toEqual(["1@0"]);
  expect(playback.current.get()).toBe(1);
  await finish();
  expect(sounding()).toEqual([]);
  await pass(299);
  expect(playback.current.get()).toBe(1);
  await pass(1);
  expect(playback.current.get()).toBe(2);
  await pass(500);
  expect(playback.position.get()).toBe(1_800);
  await pass(500);
  expect(sounding()).toEqual(["3@0"]);
  await finish();
  expect([playback.isPlaying.get(), playback.current.get()]).toEqual([false, null]);
  expect(playback.position.get()).toBe(3_000);
  expect(save.mock.lastCall).toEqual([3_000]);

  // At the end it starts again.
  playback.play();
  await pass();
  expect(sounding()).toEqual(["1@0"]);
  playback.stop();
  expect([sounding(), playback.position.get()]).toEqual([[], 0]);
});

test("it starts at a row, pauses and goes on where it was", async () => {
  const { playback } = start([spoken(1, 0, 1_000), spoken(2, 5_000, 8_000)]);
  playback.playFrom(2);
  await pass();
  expect([sounding(), playback.position.get()]).toEqual([["2@0"], 5_000]);
  for (const audio of heard) audio.currentTime = 1.50025;
  await pass(100);
  playback.pause();
  await pass();
  expect([sounding(), playback.position.get()]).toEqual([[], 6_500.25]);
  playback.play();
  await pass();
  expect(sounding()).toEqual(["2@1.50025"]);
});

test("the Timeline moves the playback, which goes on only if it did before", async () => {
  const { playback, save } = start([spoken(1, 0, 1_000), spoken(2, 1_300, 3_000)]);
  const slots = withPosition(
    createSlots(async () => {}),
    playback,
  );
  const key = "plugin:bottom-panel::viiiv.timeline:position";
  slots.input(key, 1_800);
  await slots.commit(key);
  await pass();
  expect([sounding(), slots.get(key)?.value]).toEqual([[], 1_800]);
  expect(save.mock.lastCall).toEqual([1_800]);

  playback.play();
  await pass();
  expect(sounding()).toEqual(["2@0.5"]);
  slots.input(key, 200);
  expect(sounding()).toEqual([]);
  playback.adopt(999);
  await slots.commit(key);
  await pass();
  expect(sounding()).toEqual(["1@0.2"]);
  playback.adopt(999);
  expect(playback.position.get()).toBe(200);
  playback.pause();
  await pass();
  playback.adopt(999);
  expect(slots.get(key)?.value).toBe(999);
});

test("only one sound is heard, and what cannot be heard is told", async () => {
  const { playback, report, onNothing, load, lines } = start([spoken(1, 0, 1_000)]);
  playback.play();
  await pass();
  await play(async () => new Uint8Array(7), "7.wav");
  await pass();
  expect([sounding(), playback.isPlaying.get()]).toEqual([["7@0"], false]);
  expect(report).not.toHaveBeenCalled();

  lines[0] = spoken(2, 0, 1_000);
  load.mockRejectedValueOnce("gone");
  playback.play();
  await pass();
  expect([report.mock.lastCall, playback.isPlaying.get()]).toEqual([["gone"], false]);

  // The voice was made again under the same name.
  playback.play();
  await pass();
  expect(sounding()).toEqual(["2@0"]);
  playback.stop();

  lines.length = 0;
  playback.play();
  await pass();
  expect([onNothing.mock.calls.length, playback.isPlaying.get()]).toEqual([1, false]);
});

test("a voice that could not be fetched ahead is fetched again at its turn", async () => {
  const { playback, report, load } = start([spoken(1, 0, 1_000), spoken(2, 1_300, 2_000)]);
  load.mockResolvedValueOnce(new Uint8Array(1)).mockRejectedValueOnce("gone");
  playback.play();
  await pass();
  await finish();
  await pass(300);
  expect(sounding()).toEqual(["2@0"]);
  expect(report).not.toHaveBeenCalled();
});

test("a line that moves while it is heard does not come again", async () => {
  const { playback, lines } = start([spoken(1, 0, 1_000), spoken(2, 1_300, 2_000)]);
  playback.play();
  await pass();
  lines.splice(0, 2, spoken(1, 500, 1_500), spoken(2, 1_800, 2_500));
  await finish();
  await pass(300);
  expect(sounding()).toEqual(["2@0"]);
});

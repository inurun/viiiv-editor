import { expect, test, vi } from "vitest";

import { play, startSound } from "../src/player";
import { files, players } from "./expo";

const sound = (byte: number) => async () => new Uint8Array([byte]);
const started = (count: number) => vi.waitFor(() => expect(players).toHaveLength(count));

test("a new sound replaces the one before, and no file is left after the end", async () => {
  const first = play(sound(1), "first.wav");
  await started(1);
  await vi.waitFor(() => players[0]!.report({ playing: true, didJustFinish: false, error: null }));
  await first;
  const second = play(sound(2), "second.wav");
  await started(2);
  expect(players[0]!.isRemoved).toBe(true);
  expect([...files.values()]).toEqual([new Uint8Array([2])]);
  expect(players[1]!.uri).toMatch(/\.wav$/);
  await vi.waitFor(() => players[1]!.report({ playing: true, didJustFinish: false, error: null }));
  await second;
  players[1]!.report({ playing: false, didJustFinish: true, error: null });
  expect(files.size).toBe(0);
});

test("a sound that cannot be played is an error", async () => {
  const broken = play(sound(3), "broken.wav");
  await started(3);
  await vi.waitFor(() => players[2]!.report({ playing: false, didJustFinish: false, error: "no" }));
  await expect(broken).rejects.toThrow("no");
  expect(files.size).toBe(0);
});

const status = { playing: false, didJustFinish: false, isLoaded: true, error: null };

test("a sound starts in the middle once it is there, and tells how it ended", async () => {
  const line = startSound(new Uint8Array([4]), "line.wav", 1_500);
  const player = players.at(-1)!;
  await Promise.resolve();
  expect(player.calls).toEqual([]);
  player.report(status);
  await vi.waitFor(() => expect(player.calls).toEqual(["seek 1.5", "play"]));
  // The player tells its place only after it has begun.
  expect(line.ms()).toBe(1_500);
  player.report({ ...status, didJustFinish: true });
  expect(await line.isDone).toBe(true);
  expect(player.isRemoved).toBe(true);
});

test("a sound that is stopped or replaced was not heard to its end", async () => {
  const first = startSound(new Uint8Array([5]), "first.wav");
  const second = startSound(new Uint8Array([6]), "second.wav");
  expect(await first.isDone).toBe(false);
  second.stop();
  second.stop();
  expect(await second.isDone).toBe(false);
  expect(files.size).toBe(0);
});

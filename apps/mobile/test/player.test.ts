import { expect, test, vi } from "vitest";

import { play } from "../src/player";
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

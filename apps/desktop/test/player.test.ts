import { beforeEach, expect, test, vi } from "vitest";

import { play } from "../src/player";

const { sounds } = vi.hoisted(() => ({
  sounds: new Map<string, PromiseWithResolvers<ArrayBuffer>>(),
}));

vi.mock("../src/ipc", () => ({
  ipc: {
    artifact(_: string, path: string) {
      const sound = Promise.withResolvers<ArrayBuffer>();
      sounds.set(path, sound);
      return sound.promise;
    },
  },
}));

type Playing = { url: string; isPaused: boolean; started: PromiseWithResolvers<void> };
const played: Playing[] = [];

// Like a browser, pausing before playback has started rejects play().
class FakeAudio extends EventTarget {
  readonly #playing: Playing;

  constructor(url: string) {
    super();
    this.#playing = { url, isPaused: false, started: Promise.withResolvers() };
  }

  play() {
    played.push(this.#playing);
    return this.#playing.started.promise;
  }

  pause() {
    this.#playing.isPaused = true;
    this.#playing.started.reject(new DOMException("interrupted", "AbortError"));
  }
}

const bytes = (length: number) => new ArrayBuffer(length);
const playing = () => played.filter(({ isPaused }) => !isPaused).map(({ url }) => url);

beforeEach(() => {
  played.length = 0;
  vi.stubGlobal("Audio", FakeAudio);
  vi.spyOn(URL, "createObjectURL").mockImplementation((blob) => `${(blob as Blob).size}`);
  vi.spyOn(URL, "revokeObjectURL").mockImplementation(() => {});
});

test("an older sound that arrives late is not played", async () => {
  const older = play("p", "older.wav");
  const newer = play("p", "newer.wav");
  sounds.get("newer.wav")!.resolve(bytes(2));
  await vi.waitFor(() => expect(playing()).toEqual(["2"]));
  sounds.get("older.wav")!.resolve(bytes(1));
  await older;
  expect(played.map(({ url }) => url)).toEqual(["2"]);
  played[0]!.started.resolve();
  await newer;
});

test("interrupting a sound before it starts is not an error", async () => {
  const older = play("p", "older.wav");
  sounds.get("older.wav")!.resolve(bytes(1));
  await vi.waitFor(() => expect(playing()).toEqual(["1"]));
  const newer = play("p", "newer.wav");
  sounds.get("newer.wav")!.resolve(bytes(2));
  await older;
  expect(playing()).toEqual(["2"]);
  played[1]!.started.resolve();
  await newer;
});

test("only the latest request reports a failure", async () => {
  const older = play("p", "older.wav");
  const newer = play("p", "newer.wav");
  sounds.get("older.wav")!.reject(new Error("older"));
  sounds.get("newer.wav")!.reject(new Error("newer"));
  await older;
  await expect(newer).rejects.toThrow("newer");
});

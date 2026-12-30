import { createSelection, createValue, isPositionSlot } from "@viiiv/client";
import type { Slot, Slots } from "@viiiv/ui-tree";

import { startSound, type Sound } from "../player";

export type HeardVoice = { plugin: string; artifact: string };
export type HeardLine = {
  row: number;
  index: number;
  startMs: number;
  endMs: number;
  // Nothing is heard for its time without one.
  voice: HeardVoice | null;
};
export type Heard = { lengthMs: number; line: HeardLine | null };

const TICK_MS = 100;

type Ends = {
  // What is heard at `ms` or next, or from `row` on.
  heard: (row: number | null, ms: number) => Promise<Heard>;
  load: (voice: HeardVoice) => Promise<Uint8Array>;
  // Lets the Timeline know where the playback is.
  save: (ms: number) => Promise<void>;
  report: (reason: unknown) => void;
  // Nothing of the Script can be heard.
  onNothing: () => void;
};

type From = { row: number | null; ms: number };

// Plays the lines of a Script one after the other. Only the latest request goes on.
export function createPlayback({ heard, load, save, report, onNothing }: Ends) {
  const position = createValue(0);
  const isPlaying = createValue(false);
  // The row that is heard. Only the two rows that a step is about hear of it.
  const current = createSelection();
  const line = createValue<HeardLine | null>(null);
  let turn = 0;
  let sound: Sound | null = null;
  let wake: (() => void) | null = null;
  let isScrubbing = false;
  let goesOn = false;
  let saving = 0;
  let next: { voice: HeardVoice; sound: Promise<Uint8Array> } | null = null;

  const isNext = (voice: HeardVoice) =>
    next?.voice.artifact === voice.artifact && next.voice.plugin === voice.plugin;

  // Fetches a sound while the one before is still heard.
  function fetch(voice: HeardVoice) {
    if (next && isNext(voice)) return next.sound;
    const own = { voice, sound: load(voice) };
    next = own;
    // A failure counts only once it is the turn of the line, and may be over at the next try.
    own.sound.catch(() => {
      if (next === own) next = null;
    });
    return own.sound;
  }

  const show = (at: HeardLine | null) => {
    line.set(at);
    current.select(at?.row ?? null);
  };

  async function keep(ms = position.get()) {
    saving++;
    try {
      await save(Math.round(ms));
    } catch (reason) {
      report(reason);
    } finally {
      saving--;
    }
  }

  // Tells every now and then where it is, until it is there or somebody wakes it.
  function pass(ms: () => number, until: Promise<unknown>) {
    const timer = setInterval(() => position.set(ms()), TICK_MS);
    return until.finally(() => clearInterval(timer));
  }

  function sleep(from: number, to: number) {
    const began = performance.now();
    const promise = new Promise<void>((resolve) => {
      const timer = setTimeout(resolve, to - from);
      wake = () => {
        clearTimeout(timer);
        resolve();
      };
    });
    return pass(() => Math.min(to, from + performance.now() - began), promise);
  }

  function halt() {
    turn++;
    wake?.();
    sound?.stop();
    sound = null;
    isPlaying.set(false);
  }

  async function run({ row, ms }: From) {
    halt();
    const own = turn;
    const isOver = () => own !== turn;
    isPlaying.set(true);
    let at = ms;
    let last: number | null = null;
    let found = await heard(row, ms);
    if (isOver()) return;
    // After the end it starts again.
    if (!found.line && row === null && ms > 0) {
      at = 0;
      found = await heard(null, 0);
      if (isOver()) return;
    }
    if (!found.line) {
      halt();
      onNothing();
      return;
    }
    if (row !== null) at = found.line.startMs;
    for (;;) {
      const heardNow: HeardLine | null = found.line;
      if (!heardNow) break;
      const { startMs, endMs, voice } = heardNow;
      // The lines before it may have changed since, so it would come again.
      if (heardNow.row !== last) {
        last = heardNow.row;
        const bytes = voice && fetch(voice);
        position.set(at);
        if (at < startMs) {
          await sleep(at, startMs);
          if (isOver()) return;
          at = startMs;
        }
        const loaded = await bytes;
        if (isOver()) return;
        show(heardNow);
        position.set(at);
        void keep(at);
        heard(null, endMs).then(
          (then) => {
            if (!isOver() && then.line?.voice) void fetch(then.line.voice);
          },
          () => {},
        );
        if (loaded) {
          const started = startSound(loaded, voice!.artifact, at - startMs);
          sound = started;
          const end = started.isStarted.then(() => started.isDone);
          const isDone = await pass(
            () => startMs + started.ms(),
            Promise.race([started.isDone, end]),
          );
          if (isOver()) return;
          if (!isDone) {
            // Something else is heard now.
            pause();
            return;
          }
        } else {
          await sleep(at, endMs);
          if (isOver()) return;
        }
      }
      at = endMs;
      found = await heard(null, endMs);
      if (isOver()) return;
    }
    halt();
    show(null);
    position.set(at);
    void keep();
  }

  function start(from: From) {
    const own = turn + 1;
    run(from).catch((reason: unknown) => {
      if (own !== turn) return;
      halt();
      report(reason);
    });
  }

  function pause() {
    if (!isPlaying.get()) return;
    halt();
    void keep();
  }

  return {
    position,
    isPlaying,
    current,
    line,
    play: () => start({ row: null, ms: position.get() }),
    playFrom: (row: number) => start({ row, ms: 0 }),
    pause,
    stop() {
      halt();
      show(null);
      position.set(0);
      void keep();
    },
    // Follows a person who looks for a place, without a sound.
    preview(ms: number) {
      if (!isScrubbing) goesOn = isPlaying.get();
      isScrubbing = true;
      halt();
      position.set(ms);
    },
    async seek() {
      if (!isScrubbing) return;
      isScrubbing = false;
      show(null);
      if (goesOn) start({ row: null, ms: position.get() });
      await keep();
    },
    // What the Timeline knows counts unless this window knows better.
    adopt(ms: number) {
      if (!isPlaying.get() && !isScrubbing && saving === 0) position.set(ms);
    },
    // Before the Timeline does something with the position.
    keep,
  };
}

export type Playback = ReturnType<typeof createPlayback>;

// The slots of the Timeline, whose position is the one of the playback.
export function withPosition(slots: Slots, playback: Playback): Slots {
  let shown: Slot = { state: "editing", value: playback.position.get() };
  return {
    ...slots,
    get(key) {
      if (!isPositionSlot(key)) return slots.get(key);
      const value = playback.position.get();
      if (shown.value !== value) shown = { state: "editing", value };
      return shown;
    },
    subscribe: (key, listener) =>
      isPositionSlot(key) ? playback.position.subscribe(listener) : slots.subscribe(key, listener),
    input(key, value) {
      if (isPositionSlot(key)) playback.preview(value as number);
      else slots.input(key, value);
    },
    commit: (key) => (isPositionSlot(key) ? playback.seek() : slots.commit(key)),
  };
}

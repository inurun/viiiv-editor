import { createPlayer } from "@viiiv/client";

// Where the name of the type is not the end of the name of the file.
const TYPES: Record<string, string> = { m4a: "mp4", mp3: "mpeg", oga: "ogg" };

export type Sound = {
  // Tells whether it was heard to its end. Another sound or `stop` ends it before.
  isDone: Promise<boolean>;
  // Fails if it cannot be played, or ends before it has begun.
  isStarted: Promise<void>;
  // How much of it was heard, from its start.
  ms: () => number;
  stop: () => void;
};

const nothing = () => {};

let stop = nothing;

// One sound at a time is heard in the window.
export function startSound(bytes: Uint8Array, artifact: string, fromMs = 0): Sound {
  stop();
  const extension = artifact.split(".").at(-1)!.toLowerCase();
  const type = `audio/${TYPES[extension] ?? extension}`;
  const url = URL.createObjectURL(new Blob([bytes as Uint8Array<ArrayBuffer>], { type }));
  const audio = new Audio(url);
  let resolve: (isWhole: boolean) => void = nothing;
  const isDone = new Promise<boolean>((done) => (resolve = done));
  if (fromMs > 0) audio.currentTime = fromMs / 1_000;
  const end = (isWhole: boolean) => {
    if (stop !== own) return;
    stop = nothing;
    // Comes before `isStarted` fails because of the pause.
    resolve(isWhole);
    audio.pause();
    URL.revokeObjectURL(url);
  };
  const own = () => end(false);
  stop = own;
  audio.addEventListener("ended", () => end(true));
  return { isDone, isStarted: audio.play(), ms: () => audio.currentTime * 1_000, stop: own };
}

export const play = createPlayer((sound: Uint8Array, artifact) => {
  return startSound(sound, artifact).isStarted;
});

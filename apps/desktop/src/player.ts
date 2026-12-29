import { createPlayer } from "@viiiv/client";

// Where the name of the type is not the end of the name of the file.
const TYPES: Record<string, string> = { m4a: "mp4", mp3: "mpeg", oga: "ogg" };

let stop = () => {};

function start(sound: Uint8Array, artifact: string) {
  stop();
  const extension = artifact.split(".").at(-1)!.toLowerCase();
  const type = `audio/${TYPES[extension] ?? extension}`;
  const url = URL.createObjectURL(new Blob([sound as Uint8Array<ArrayBuffer>], { type }));
  const audio = new Audio(url);
  stop = () => {
    audio.pause();
    URL.revokeObjectURL(url);
    stop = () => {};
  };
  audio.addEventListener("ended", stop);
  return audio.play();
}

export const play = createPlayer(start);

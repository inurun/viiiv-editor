import { createPlayer } from "@viiiv/client";

let stop = () => {};

function start(sound: Uint8Array, artifact: string) {
  stop();
  const type = `audio/${artifact.split(".").at(-1)}`;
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

import { createPlayer } from "@viiiv/client";

import { ipc } from "./ipc";

let stop = () => {};

function start(sound: ArrayBuffer, artifact: string) {
  stop();
  const type = `audio/${artifact.split(".").at(-1)}`;
  const url = URL.createObjectURL(new Blob([sound], { type }));
  const audio = new Audio(url);
  stop = () => {
    audio.pause();
    URL.revokeObjectURL(url);
    stop = () => {};
  };
  audio.addEventListener("ended", stop);
  return audio.play();
}

const playLatest = createPlayer(start);

export const play = (plugin: string, artifact: string) =>
  playLatest(() => ipc.artifact(plugin, artifact), artifact);

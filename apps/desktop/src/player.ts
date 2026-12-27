import { ipc } from "./ipc";

let latest = 0;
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

// Only the latest request plays or fails. An earlier one ends silently, however late its sound arrives.
export async function play(plugin: string, artifact: string) {
  const request = ++latest;
  try {
    const sound = await ipc.artifact(plugin, artifact);
    if (request === latest) await start(sound, artifact);
  } catch (reason) {
    if (request === latest) throw reason;
  }
}

import { ipc } from "./ipc";

let stop = () => {};

export async function play(plugin: string, artifact: string) {
  const sound = await ipc.artifact(plugin, artifact);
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
  await audio.play();
}

import { createPlayer } from "@viiiv/client";
import { createAudioPlayer, setAudioModeAsync } from "expo-audio";
import { File, Paths } from "expo-file-system";

let sounds = 0;
let stop = () => {};

async function start(sound: Uint8Array, artifact: string) {
  stop();
  // A player may keep the old sound of a name that it has already seen.
  const [type = ""] = /\.\w+$/.exec(artifact) ?? [];
  const file = new File(Paths.cache, `preview-${++sounds}${type}`);
  file.create({ overwrite: true });
  file.write(sound);
  const player = createAudioPlayer({ uri: file.uri });
  stop = () => {
    stop = () => {};
    player.remove();
    file.delete();
  };
  const stopThis = stop;
  await setAudioModeAsync({ playsInSilentMode: true });
  if (stop !== stopThis) return;
  await new Promise<void>((resolve, reject) => {
    player.addListener("playbackStatusUpdate", ({ playing, didJustFinish, error }) => {
      if (error !== null) reject(new Error(error));
      if (playing) resolve();
      if ((didJustFinish || error !== null) && stop === stopThis) stop();
    });
    player.play();
  });
}

export const play = createPlayer(start);

import { createPlayer, type Sound, type Speaker } from "@viiiv/client";
import { currentWords } from "@viiiv/i18n";
import { createAudioPlayer, setAudioModeAsync } from "expo-audio";
import { File, Paths } from "expo-file-system";
import { Alert } from "react-native";

const nothing = () => {};

function deferred<T>() {
  let settle: { resolve: (value: T) => void; reject: (reason: Error) => void };
  const promise = new Promise<T>((resolve, reject) => (settle = { resolve, reject }));
  // Not everybody waits for all of them.
  promise.catch(nothing);
  return { promise, ...settle! };
}

let sounds = 0;
let stop = nothing;

// One sound at a time is heard in the app.
export function startSound(bytes: Uint8Array, artifact: string, fromMs = 0): Sound {
  stop();
  // A player may keep the old sound of a name that it has already seen.
  const [type = ""] = /\.\w+$/.exec(artifact) ?? [];
  const file = new File(Paths.cache, `preview-${++sounds}${type}`);
  file.create({ overwrite: true });
  file.write(bytes);
  const player = createAudioPlayer({ uri: file.uri });

  const loaded = deferred<void>();
  const started = deferred<void>();
  const done = deferred<boolean>();

  const leave = () => {
    if (stop === own) stop = nothing;
    player.remove();
    file.delete();
  };
  const fail = (reason: Error) => {
    if (stop !== own) return;
    leave();
    started.reject(reason);
    done.reject(reason);
  };
  const end = (isWhole: boolean) => {
    if (stop !== own) return;
    leave();
    done.resolve(isWhole);
    started.resolve();
  };
  const own = () => end(false);
  stop = own;

  player.addListener("playbackStatusUpdate", (status) => {
    if (stop !== own) return;
    if (status.error !== null) {
      fail(new Error(status.error));
      return;
    }
    if (status.isLoaded) loaded.resolve();
    if (status.playing) started.resolve();
    if (status.didJustFinish) end(true);
  });

  async function start() {
    await setAudioModeAsync({ playsInSilentMode: true });
    // A place in a sound that is not there yet is forgotten.
    if (fromMs > 0) {
      await loaded.promise;
      if (stop === own) await player.seekTo(fromMs / 1_000);
    }
    if (stop === own) player.play();
  }
  start().catch(fail);

  return {
    isDone: done.promise,
    isStarted: started.promise,
    ms: () => Math.max(fromMs, player.currentTime * 1_000),
    stop: own,
  };
}

export const play = createPlayer(
  (sound: Uint8Array, artifact) => startSound(sound, artifact).isStarted,
);

export const speaker: Speaker = {
  startSound,
  onNothing() {
    const { nothingToPlay, nothingToPlayNote } = currentWords().shell;
    Alert.alert(nothingToPlay, nothingToPlayNote);
  },
};

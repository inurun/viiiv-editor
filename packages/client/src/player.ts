// Only the latest request plays or fails. An earlier one ends silently, however late its sound arrives.
export function createPlayer<Sound>(start: (sound: Sound, artifact: string) => Promise<void>) {
  let latest = 0;
  return async (load: () => Promise<Sound>, artifact: string) => {
    const request = ++latest;
    try {
      const sound = await load();
      if (request === latest) await start(sound, artifact);
    } catch (reason) {
      if (request === latest) throw reason;
    }
  };
}

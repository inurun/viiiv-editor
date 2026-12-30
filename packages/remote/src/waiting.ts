import { everywhere, type Text } from "@viiiv/i18n";

type Waiting<T> = { resolve: (value: T) => void; reject: (reason: Text) => void };

// Questions that are never asked again by themselves, since the Host may have done them already.
export function createWaiting<T>(isOnline: () => boolean) {
  const waiting = new Map<number, Waiting<T>>();
  let lastId = 0;

  return {
    ask: (send: (id: number) => void) =>
      new Promise<T>((resolve, reject) => {
        if (!isOnline()) {
          reject(everywhere((t) => t.remote.notConnected));
          return;
        }
        const id = ++lastId;
        waiting.set(id, { resolve, reject });
        send(id);
      }),
    settle(id: number, value: T | undefined, error: Text | null) {
      const found = waiting.get(id);
      waiting.delete(id);
      if (error === null) found?.resolve(value as T);
      else found?.reject(error);
    },
    failAll(reason: Text) {
      for (const { reject } of waiting.values()) reject(reason);
      waiting.clear();
    },
  };
}

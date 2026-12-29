type Waiting<T> = { resolve: (value: T) => void; reject: (reason: string) => void };

// Questions that are never asked again by themselves, since the Host may have done them already.
export function createWaiting<T>(isOnline: () => boolean) {
  const waiting = new Map<number, Waiting<T>>();
  let lastId = 0;

  return {
    ask: (send: (id: number) => void) =>
      new Promise<T>((resolve, reject) => {
        if (!isOnline()) {
          reject("Not connected to the PC");
          return;
        }
        const id = ++lastId;
        waiting.set(id, { resolve, reject });
        send(id);
      }),
    settle(id: number, value: T | undefined, error: string | null) {
      const found = waiting.get(id);
      waiting.delete(id);
      if (error === null) found?.resolve(value as T);
      else found?.reject(error);
    },
    failAll(reason: string) {
      for (const { reject } of waiting.values()) reject(reason);
      waiting.clear();
    },
  };
}

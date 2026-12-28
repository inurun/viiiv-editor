import type { AccountManager, Capability, Manager } from "@viiiv/client";

type Action =
  | { type: "refresh" }
  | { type: "install"; plugin: string; sha256: string }
  | { type: "sideload"; from: string }
  | { type: "remove" | "revoke" | "reload"; plugin: string }
  | { type: "enable"; plugin: string; isEnabled: boolean }
  | { type: "approve"; plugin: string; shown: Capability[] }
  | { type: "setOrigin"; plugin: string; endpoint: string; origin: string | null }
  | { type: "updateApp"; version: string }
  | { type: "startEmail"; email: string }
  | { type: "verifyEmail"; code: string }
  | { type: "startGoogle" | "cancelSignIn" | "refreshAccount" | "signOut" };

type Waiting = { resolve: () => void; reject: (reason: string) => void };

// Actions are never sent again by themselves. After a lost connection the store shows what came of them.
export function createManager(send: (message: unknown) => void, isOnline: () => boolean) {
  const waiting = new Map<number, Waiting>();
  let lastId = 0;

  const run = (action: Action) =>
    new Promise<void>((resolve, reject) => {
      if (!isOnline()) {
        reject("PC に接続していません");
        return;
      }
      const id = ++lastId;
      waiting.set(id, { resolve, reject });
      send({ type: "manage", id, action });
    });

  const manager: Manager = {
    refresh: () => run({ type: "refresh" }),
    install: ({ id, sha256 }) => run({ type: "install", plugin: id, sha256 }),
    sideload: (from) => run({ type: "sideload", from }),
    remove: (plugin) => run({ type: "remove", plugin }),
    enable: (plugin, isEnabled) => run({ type: "enable", plugin, isEnabled }),
    approve: (plugin, shown) => run({ type: "approve", plugin, shown }),
    revoke: (plugin) => run({ type: "revoke", plugin }),
    setOrigin: (plugin, endpoint, origin) => run({ type: "setOrigin", plugin, endpoint, origin }),
    reload: (plugin) => run({ type: "reload", plugin }),
    updateApp: (version) => run({ type: "updateApp", version }),
  };

  const accountManager: AccountManager = {
    startEmail: (email) => run({ type: "startEmail", email }),
    verifyEmail: (code) => run({ type: "verifyEmail", code }),
    startGoogle: () => run({ type: "startGoogle" }),
    cancelSignIn: () => run({ type: "cancelSignIn" }),
    refresh: () => run({ type: "refreshAccount" }),
    signOut: () => run({ type: "signOut" }),
  };

  return {
    manager,
    accountManager,
    receive(id: number, error: string | null) {
      const found = waiting.get(id);
      waiting.delete(id);
      if (error === null) found?.resolve();
      else found?.reject(error);
    },
    failAll(reason: string) {
      for (const { reject } of waiting.values()) reject(reason);
      waiting.clear();
    },
  };
}

import type { AccountManager, Capability, Login, Manager } from "@viiiv/client";
import { everywhere, type Text } from "@viiiv/i18n";

import { createWaiting } from "./waiting.ts";

type Action =
  | { type: "refresh" }
  | { type: "install"; plugin: string; sha256: string }
  | { type: "sideload"; from: string }
  | { type: "remove" | "revoke" | "reload"; plugin: string }
  | { type: "enable"; plugin: string; isEnabled: boolean }
  | { type: "approve"; plugin: string; shown: Capability[] }
  | { type: "setOrigin"; plugin: string; endpoint: string; origin: string | null }
  | { type: "setProgram"; plugin: string; program: string; path: string | null }
  | { type: "setLogin"; plugin: string; endpoint: string; login: Login | null }
  | { type: "updateApp"; version: string }
  | { type: "finishSignIn"; url: string }
  | {
      type: "startSignIn" | "startSignInOnDevice" | "cancelSignIn" | "refreshAccount" | "signOut";
    };

export type DeviceAccountManager = AccountManager & {
  // Returns the page to open in the browser of this device instead of the PC.
  startSignInOnDevice: () => Promise<string>;
};

// After a lost connection the store shows what came of the actions.
export function createManager(send: (message: unknown) => void, isOnline: () => boolean) {
  const waiting = createWaiting<string | undefined>(isOnline);

  const ask = (action: Action) => waiting.ask((id) => send({ type: "manage", id, action }));
  const run = async (action: Action) => void (await ask(action));

  const manager: Manager = {
    refresh: () => run({ type: "refresh" }),
    install: ({ id, sha256 }) => run({ type: "install", plugin: id, sha256 }),
    sideload: (from) => run({ type: "sideload", from }),
    remove: (plugin) => run({ type: "remove", plugin }),
    enable: (plugin, isEnabled) => run({ type: "enable", plugin, isEnabled }),
    approve: (plugin, shown) => run({ type: "approve", plugin, shown }),
    revoke: (plugin) => run({ type: "revoke", plugin }),
    setOrigin: (plugin, endpoint, origin) => run({ type: "setOrigin", plugin, endpoint, origin }),
    setProgram: (plugin, program, path) => run({ type: "setProgram", plugin, program, path }),
    setLogin: (plugin, endpoint, login) => run({ type: "setLogin", plugin, endpoint, login }),
    reload: (plugin) => run({ type: "reload", plugin }),
    updateApp: (version) => run({ type: "updateApp", version }),
  };

  const accountManager: DeviceAccountManager = {
    startSignIn: () => run({ type: "startSignIn" }),
    async startSignInOnDevice() {
      const page = await ask({ type: "startSignInOnDevice" });
      if (page === undefined) throw everywhere((t) => t.remote.noPage);
      return page;
    },
    finishSignIn: (url) => run({ type: "finishSignIn", url }),
    cancelSignIn: () => run({ type: "cancelSignIn" }),
    refresh: () => run({ type: "refreshAccount" }),
    signOut: () => run({ type: "signOut" }),
  };

  return {
    manager,
    accountManager,
    receive: (id: number, error: Text | null, page?: string) => waiting.settle(id, page, error),
    failAll: waiting.failAll,
  };
}

import {
  createValue,
  type Account,
  type AccountManager,
  type Manager,
  type PluginShortcuts,
  type Store,
  type Value,
} from "@viiiv/client";
import { createContext, use } from "react";

import { accountManager, ipc, manager } from "./ipc";
import { live } from "./live";

// The Host behind this window, as far as this PC may manage it. A guest sees neither value.
export type ManagedHost = {
  store: Value<Store | null>;
  account: Value<Account | null>;
  // For who does not see the store.
  shortcuts: Value<readonly PluginShortcuts[] | null>;
  manager: Manager;
  accountManager: AccountManager;
};

export const localHost: ManagedHost = {
  store: live(ipc.store, ipc.watchStore),
  account: live(ipc.account, ipc.watchAccount),
  shortcuts: createValue<readonly PluginShortcuts[] | null>(null),
  manager,
  accountManager,
};

export const projects = live(ipc.projects, ipc.watchProjects);

// Of this PC, whichever Host is behind the window.
export const keybindings = live(ipc.keybindings, ipc.watchKeybindings);

export const HostContext = createContext(localHost);
export const useHost = () => use(HostContext);

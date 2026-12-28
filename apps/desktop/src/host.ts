import type { Account, AccountManager, Manager, Store, Value } from "@viiiv/client";
import { createContext, use } from "react";

import { accountManager, ipc, manager } from "./ipc";
import { live } from "./live";

// The Host behind this window, as far as this PC may manage it. A guest sees neither value.
export type ManagedHost = {
  store: Value<Store | null>;
  account: Value<Account | null>;
  manager: Manager;
  accountManager: AccountManager;
};

export const localHost: ManagedHost = {
  store: live(ipc.store, ipc.watchStore),
  account: live(ipc.account, ipc.watchAccount),
  manager,
  accountManager,
};

export const projects = live(ipc.projects, ipc.watchProjects);

export const HostContext = createContext(localHost);
export const useHost = () => use(HostContext);

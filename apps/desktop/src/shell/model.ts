import type { Workspace } from "@viiiv/client";
import { type Text } from "@viiiv/i18n";
import { createContext, type ReactNode } from "react";

import type { ipc, Project, ScriptView } from "../ipc";
import type { Session } from "../session";

const PLACES = ["scripts", "assets", "plugins", "store"] as const;

// What a Project has besides its open Script.
export type Place = (typeof PLACES)[number];
export type Screen = "script" | "export" | `mode:${string}` | Place | "projects" | "settings";

export const isPlace = (screen: Screen): screen is Place =>
  (PLACES as readonly string[]).includes(screen);

// What the shell shows, whether the Host is on this PC or on another one.
export type Model = {
  project: { id: string; name: Text; path?: string | null; scripts: readonly string[] } | undefined;
  workspace: Workspace | null;
  // The same Script with what only this PC can do to it.
  session: Session | null;
  isOnline: boolean;
  // Names the other PC that the Host is on, and what this person may do there.
  elsewhere: string | null;
  open: (script: string) => void;
  // Missing if this person may not. The new Script opens by itself.
  create?: (script: string) => Promise<void>;
  // Only on the PC of the Host, since who may see a Script depends on its name.
  manageScripts?: {
    rename: (script: string, to: string) => Promise<void>;
    remove: (script: string) => Promise<void>;
  };
  // What is in the Scripts, where `query` is looked for too. Missing if the Host is on another PC.
  describeScripts?: (query: string) => Promise<ScriptView[]>;
  // The files in the folder of the Project. Missing if it is on another PC.
  assets?: Pick<typeof ipc, "assets" | "asset" | "openProjectFolder">;
  // Only while something is wrong.
  banner: ReactNode;
  // Goes back to the Project of this window through `StayContext`.
  projects: ReactNode;
  // What can be shared from here. Null if only the other PC can invite.
  shared: readonly Project[] | null;
};

export const StayContext = createContext(() => {});

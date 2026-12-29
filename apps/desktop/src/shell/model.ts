import type { Workspace } from "@viiiv/client";
import { createContext, type ReactNode } from "react";

import type { Project } from "../ipc";
import type { Session } from "../session";

const PLACES = ["scripts", "assets", "plugins", "store"] as const;

// What a Project has besides its open Script.
export type Place = (typeof PLACES)[number];
export type Screen = "script" | "export" | `mode:${string}` | Place | "projects" | "settings";

export const isPlace = (screen: Screen): screen is Place =>
  (PLACES as readonly string[]).includes(screen);

// What the shell shows, whether the Host is on this PC or on another one.
export type Model = {
  project: { id: string; name: string; scripts: readonly string[] } | undefined;
  workspace: Workspace | null;
  // The same Script with what only this PC can do to it.
  session: Session | null;
  isOnline: boolean;
  // Names the other PC that the Host is on, and what this person may do there.
  elsewhere: string | null;
  open: (script: string) => void;
  // Missing if this person may not. The new Script opens by itself.
  create?: (script: string) => Promise<void>;
  // Only while something is wrong.
  banner: ReactNode;
  // Goes back to the Project of this window through `StayContext`.
  projects: ReactNode;
  // What can be shared from here. Null if only the other PC can invite.
  shared: readonly Project[] | null;
};

export const StayContext = createContext(() => {});

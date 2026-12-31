import type { Text, Words } from "@viiiv/i18n";
import { useState } from "react";

import type { Surface } from "./panel.ts";

export type Capability =
  | "manage-settings"
  | "read-voices"
  | { "read-ext": string }
  // Paths of the viiiv Cloud.
  | { "call-cloud": string[] }
  | {
      "run-command": {
        name: string;
        program: string;
        places?: string[];
        args: (
          | { literal: string }
          | { choice: string[] }
          // What the argument starts with.
          | { text: string }
          | "path"
          | "output"
        )[];
        folder: "artifacts" | "plugin-data";
        turns?: { pause_ms: number; limit_ms: number; idle_ms: number; attempts: number };
      };
    }
  | {
      "connect-http": {
        name: string;
        origin: string;
        routes: { method: string; path: string }[];
        has_login?: boolean;
      };
    };

// What a person can start with keys. The Host gets the same action as from a button on `surface`.
export type Shortcut = {
  name: string;
  title: Text;
  description: Text | null;
  // Only a suggestion, such as `Mod+Shift+S`.
  keys: string | null;
  when: "script" | "row" | "line";
  surface: Surface;
  action: string;
};

export type Endpoint = {
  name: string;
  declared: string;
  origin: string;
  // Only if the server wants one. The password never leaves the Host.
  login: { user: string | null } | null;
};

// A program that a plugin runs.
export type Program = {
  name: string;
  // Where it is on the PC if nobody has chosen another. Null if that is not known.
  usual: string | null;
  chosen: string | null;
};

export type Login = { user: string; password: string };

export type Tier = "built-in" | "official" | "verified" | "third-party";

export type Category = "speakers" | "visuals" | "writing" | "export" | "other";

// `surfaces` is empty if the Catalog does not say. `sha256` names exactly this offer when it is installed.
export type Offer = {
  id: string;
  name: Text;
  description: Text;
  category: Category;
  surfaces: Surface[];
  version: string;
  tier: Tier;
  sha256: string;
};

export type Plugin = {
  id: string;
  name: Text;
  description: Text;
  category: Category;
  surfaces: Surface[];
  // The others at the picker only have voices.
  keepsSpeakers: boolean;
  shortcuts: Shortcut[];
  version: string;
  tier: Tier;
  isSideloaded: boolean;
  isEnabled: boolean;
  approved: Capability[];
  pending: Capability[];
  endpoints: Endpoint[];
  programs: Program[];
  update: Offer | null;
  // The store has it in this other tier, which is no update.
  movedTo: Tier | null;
};

// The shortcuts of a plugin that is enabled and does not wait for approval.
export type PluginShortcuts = Pick<Plugin, "id" | "name" | "tier" | "shortcuts">;

export type Release = { version: string; notes: string };

export type AppStatus = { version: string } & (
  | { state: "unconfigured" | "unchecked" | "checking" | "latest" }
  | { state: "available"; release: Release }
  // How much is downloaded, or null while that is not known.
  | { state: "installing"; release: Release; percent: number | null }
  | { state: "failed"; reason: Text }
);

export type Store = {
  app: AppStatus;
  plugins: Plugin[];
  offers: Offer[];
  // `unconfigured` is a build that cannot verify a Catalog.
  catalog: { state: "unconfigured" | "unread" | "read" } | { state: "failed"; reason: Text };
};

// What a person can do in the store. Each ends when the Host has done it.
export type Manager = {
  refresh: () => Promise<void>;
  install: (offer: Offer) => Promise<void>;
  sideload: (from: string) => Promise<void>;
  remove: (plugin: string) => Promise<void>;
  enable: (plugin: string, isEnabled: boolean) => Promise<void>;
  // `shown` is what the person saw, so nothing else is approved.
  approve: (plugin: string, shown: Capability[]) => Promise<void>;
  revoke: (plugin: string) => Promise<void>;
  setOrigin: (plugin: string, endpoint: string, origin: string | null) => Promise<void>;
  // Null goes back to the declared one.
  setProgram: (plugin: string, program: string, path: string | null) => Promise<void>;
  // For the server that is in use now. Null forgets it.
  setLogin: (plugin: string, endpoint: string, login: Login | null) => Promise<void>;
  reload: (plugin: string) => Promise<void>;
  updateApp: (version: string) => Promise<void>;
};

// From the most to the least trusted.
const TIERS: readonly Tier[] = ["built-in", "official", "verified", "third-party"];

export const CATEGORIES: readonly Category[] = [
  "speakers",
  "visuals",
  "writing",
  "export",
  "other",
];

export const tierOf = (t: Words, { tier, isSideloaded }: Pick<Plugin, "tier" | "isSideloaded">) =>
  isSideloaded ? `${t.tiers[tier]} · ${t.shop.notFromStore}` : t.tiers[tier];

export function describeApp(t: Words, app: AppStatus) {
  switch (app.state) {
    case "available":
      return t.app.available(app.release.version);
    case "installing":
      return app.percent === null
        ? t.app.installing(app.release.version)
        : t.app.installingPart(app.release.version, app.percent);
    case "failed":
      return t.app.failed(t.say(app.reason));
    default:
      return t.app[app.state];
  }
}

export const describeCatalog = (t: Words, catalog: Store["catalog"]) =>
  catalog.state === "failed" ? t.shop.failed(t.say(catalog.reason)) : t.shop[catalog.state];

// Nothing is asked before a person looks.
export const isUnasked = ({ app, catalog }: Store) =>
  app.state === "unchecked" || catalog.state === "unread";

// What is in each category that has something.
export const byCategory = <Listed extends { category: Category }>(listed: readonly Listed[]) =>
  CATEGORIES.flatMap((category) => {
    const found = listed.filter((it) => it.category === category);
    return found.length > 0 ? [{ category, listed: found }] : [];
  });

// The offers of each tier that has some.
export const byTier = (offers: readonly Offer[]) =>
  TIERS.flatMap((tier) => {
    const found = offers.filter((offer) => offer.tier === tier);
    return found.length > 0 ? [{ tier, offers: found }] : [];
  });

type Installed = Pick<Offer, "id" | "version"> & { isUpdated: boolean };

// The plugin that needs access right after it was installed or updated. The store may show that
// version only later. Once it asks for nothing it is forgotten, or revoking would ask again.
export function useAsking(plugins: readonly Plugin[] = []) {
  const [installed, setInstalled] = useState<Installed | null>(null);
  const plugin = plugins.find(
    ({ id, version }) => id === installed?.id && version === installed.version,
  );
  const isAsking = plugin !== undefined && plugin.isEnabled && plugin.pending.length > 0;
  if (plugin && !isAsking) setInstalled(null);
  return {
    asking: isAsking ? plugin : undefined,
    isUpdated: installed?.isUpdated ?? false,
    ask: ({ id, version }: Offer, isUpdated: boolean) => setInstalled({ id, version, isUpdated }),
    finish: () => setInstalled(null),
  };
}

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
        args: ({ literal: string } | { choice: string[] } | "path")[];
        folder: "artifacts" | "plugin-data";
      };
    }
  | {
      "connect-http": {
        name: string;
        origin: string;
        routes: { method: string; path: string }[];
      };
    };

// What a person can start with keys. The Host gets the same action as from a button on `surface`.
export type Shortcut = {
  name: string;
  title: string;
  description: string | null;
  // Only a suggestion, such as `Mod+Shift+S`.
  keys: string | null;
  when: "script" | "row" | "line";
  surface: Surface;
  action: string;
};

export type Endpoint = { name: string; declared: string; origin: string };

export type Tier = "built-in" | "official" | "verified" | "third-party";

export type Category = "speakers" | "visuals" | "writing" | "export" | "other";

// `surfaces` is empty if the Catalog does not say. `sha256` names exactly this offer when it is installed.
export type Offer = {
  id: string;
  name: string;
  description: string;
  category: Category;
  surfaces: Surface[];
  version: string;
  tier: Tier;
  sha256: string;
};

export type Plugin = {
  id: string;
  name: string;
  description: string;
  category: Category;
  surfaces: Surface[];
  shortcuts: Shortcut[];
  version: string;
  tier: Tier;
  isSideloaded: boolean;
  isEnabled: boolean;
  approved: Capability[];
  pending: Capability[];
  endpoints: Endpoint[];
  update: Offer | null;
  // The store has it in this other tier, which is no update.
  movedTo: Tier | null;
};

// The shortcuts of a plugin that is enabled and does not wait for approval.
export type PluginShortcuts = Pick<Plugin, "id" | "name" | "tier" | "shortcuts">;

export type Release = { version: string; notes: string };

export type AppStatus = { version: string } & (
  | { state: "unconfigured" | "unchecked" | "checking" | "latest" }
  | { state: "available" | "installing"; release: Release }
  | { state: "failed"; reason: string }
);

export type Store = {
  app: AppStatus;
  plugins: Plugin[];
  offers: Offer[];
  catalog: { state: "unread" | "read" } | { state: "failed"; reason: string };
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
  reload: (plugin: string) => Promise<void>;
  updateApp: (version: string) => Promise<void>;
};

export const TIERS: Record<Tier, string> = {
  "built-in": "Built-in",
  official: "Official",
  verified: "Verified",
  "third-party": "Third-party",
};

export const CATEGORIES: Record<Category, string> = {
  speakers: "Speakers",
  visuals: "Visuals",
  writing: "Writing",
  export: "Export",
  other: "Other",
};

export const tierOf = ({ tier, isSideloaded }: Pick<Plugin, "tier" | "isSideloaded">) =>
  isSideloaded ? `${TIERS[tier]} · Not from the Store` : TIERS[tier];

export const describeMove = (movedTo: Tier) =>
  `The Store now lists it as ${TIERS[movedTo]}. To update it, remove it and install it again. Its access is asked for again.`;

export const THIRD_PARTY_WARNING =
  "Not reviewed by viiiv. Install it only if you trust its author.";
export const REMOVAL_NOTE = "Removes its access and settings. What it saved in your Scripts stays.";
export const APP_UPDATE_NOTE =
  "viiiv restarts on the PC. Open your Script there again. Scripts, settings and access stay.";

export function describeApp(app: AppStatus) {
  switch (app.state) {
    case "unconfigured":
      return "This build does not check for updates";
    case "unchecked":
      return "Not checked for updates yet";
    case "checking":
      return "Checking…";
    case "latest":
      return "Up to date";
    case "available":
      return `${app.release.version} is available`;
    case "installing":
      return `Updating to ${app.release.version}…`;
    case "failed":
      return `Can’t check for updates: ${app.reason}`;
  }
}

export function describeCatalog(catalog: Store["catalog"]) {
  switch (catalog.state) {
    case "unread":
      return "Not loaded yet";
    case "read":
      return "Up to date";
    case "failed":
      return `Can’t load the Store: ${catalog.reason}`;
  }
}

// What is in each category that has something.
export const byCategory = <Listed extends { category: Category }>(listed: readonly Listed[]) =>
  (Object.keys(CATEGORIES) as Category[]).flatMap((category) => {
    const found = listed.filter((it) => it.category === category);
    return found.length > 0 ? [{ category, listed: found }] : [];
  });

// The offers of each tier that has some, from the most to the least trusted.
export const byTier = (offers: readonly Offer[]) =>
  (Object.keys(TIERS) as Tier[]).flatMap((tier) => {
    const found = offers.filter((offer) => offer.tier === tier);
    return found.length > 0 ? [{ tier, offers: found }] : [];
  });

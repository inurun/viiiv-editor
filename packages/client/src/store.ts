import type { Surface } from "./panel.ts";

export type Capability =
  | "manage-settings"
  | "read-voices"
  | { "read-ext": string }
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

export type Endpoint = { name: string; declared: string; origin: string };

export type Tier = "built-in" | "official" | "verified" | "third-party";

// `sha256` names exactly this offer when it is installed.
export type Offer = {
  id: string;
  name: string;
  description: string;
  version: string;
  tier: Tier;
  sha256: string;
};

export type Plugin = {
  id: string;
  name: string;
  description: string;
  surfaces: Surface[];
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
  "built-in": "標準",
  official: "公式",
  verified: "確認済み",
  "third-party": "第三者",
};

export const tierOf = ({ tier, isSideloaded }: Pick<Plugin, "tier" | "isSideloaded">) =>
  isSideloaded ? `${TIERS[tier]}・ストア外` : TIERS[tier];

export const describeMove = (movedTo: Tier) =>
  `ストアでの区分が「${TIERS[movedTo]}」に変わりました。更新するには、削除してから入れ直してください。許可は聞き直します。`;

export const THIRD_PARTY_WARNING =
  "第三者の Plugin です。viiiv は中身を確かめていません。作者を信頼できるときだけ入れてください。";
export const REMOVAL_NOTE = "許可と設定を消します。台本に保存したデータは残ります。";
export const APP_UPDATE_NOTE =
  "PC の viiiv が再起動します。Script は PC で開き直してください。台本・設定・許可は残ります。";

export function describeApp(app: AppStatus) {
  switch (app.state) {
    case "unconfigured":
      return "このビルドは更新を確認しません";
    case "unchecked":
      return "更新を確認していません";
    case "checking":
      return "確認しています…";
    case "latest":
      return "最新です";
    case "available":
      return `${app.release.version} に更新できます`;
    case "installing":
      return `${app.release.version} に更新しています…`;
    case "failed":
      return `更新を確認できません：${app.reason}`;
  }
}

export function describeCatalog(catalog: Store["catalog"]) {
  switch (catalog.state) {
    case "unread":
      return "一覧を取得していません";
    case "read":
      return "一覧は最新です";
    case "failed":
      return `一覧を取得できません：${catalog.reason}`;
  }
}

// The offers of each tier that has some, from the most to the least trusted.
export const byTier = (offers: readonly Offer[]) =>
  (Object.keys(TIERS) as Tier[]).flatMap((tier) => {
    const found = offers.filter((offer) => offer.tier === tier);
    return found.length > 0 ? [{ tier, offers: found }] : [];
  });

import assert from "node:assert/strict";
import { test } from "node:test";

import { wordsOf } from "@viiiv/i18n";

import { describe, partsOf, runsCommand } from "../src/describe.ts";
import {
  byCategory,
  byTier,
  describeApp,
  describeCatalog,
  isUnasked,
  tierOf,
  type Capability,
  type Offer,
  type Tier,
} from "../src/store.ts";

const t = wordsOf("en");
const unchanged = { endpoints: [], programs: [] };

test("a command is shown with every argument and stands out", () => {
  const command: Capability = {
    "run-command": {
      name: "encode",
      program: "ffmpeg",
      args: [{ literal: "-i x" }, "path", { choice: ["wav", "mp3"] }],
      folder: "artifacts",
    },
  };
  assert.equal(
    describe(t, command, unchanged),
    'Run ffmpeg "-i x" <a file in the Plugin’s own folder of the Project> <"wav" or "mp3">',
  );
  assert.equal(
    partsOf(t, command, unchanged).detail,
    describe(t, command, unchanged).slice("Run ffmpeg ".length),
  );
  assert.equal(
    describe(wordsOf("ja"), command, unchanged),
    'ffmpeg "-i x" <プロジェクト内にあるプラグイン専用フォルダーのファイル> <"wav" または "mp3"> を実行する',
  );
  assert.equal(runsCommand([{ "read-ext": "pitch" }, command]), true);
  assert.equal(runsCommand([{ "read-ext": "pitch" }, "read-voices"]), false);
  assert.equal(describe(t, "read-voices", unchanged), "Read audio made by other Plugins");
});

test("a program is shown with where it is looked for, or with what a person chose", () => {
  const command: Capability = {
    "run-command": {
      name: "speak",
      program: "talk",
      places: ["/a/talk", "C:\\a\\talk.exe"],
      args: [{ text: "--say=" }, "output"],
      folder: "artifacts",
    },
  };
  const file = "<a file in the Plugin’s own folder of the Project>";
  assert.equal(
    describe(t, command, unchanged),
    `Run talk (from /a/talk or C:\\a\\talk.exe if it is there) --say=<any text> ${file}`,
  );
  const programs = [{ name: "talk", usual: null, chosen: "/b/other" }];
  assert.equal(
    describe(t, command, { ...unchanged, programs }),
    `Run /b/other (was talk) --say=<any text> ${file}`,
  );
});

test("a server that a person changed is shown with the declared one", () => {
  const declared = "http://127.0.0.1:50021";
  const http = {
    "connect-http": { name: "engine", origin: declared, routes: [{ method: "GET", path: "/a" }] },
  };
  const endpoint = { name: "engine", declared, origin: declared, login: null };
  assert.equal(
    describe(t, http, { ...unchanged, endpoints: [endpoint] }),
    `Connect to ${declared} (GET /a)`,
  );
  const origin = "http://192.0.2.1:50021";
  assert.equal(
    describe(t, http, {
      ...unchanged,
      endpoints: [{ ...endpoint, origin }],
    }),
    `Connect to ${origin} (was ${declared}) (GET /a)`,
  );
  const guarded: Capability = {
    "connect-http": { ...http["connect-http"], has_login: true },
  };
  assert.match(
    describe(t, guarded, { ...unchanged, endpoints: [endpoint] }),
    /\(GET \/a\)\. .*password/,
  );
});

const offer = (tier: Tier): Offer => ({
  id: tier,
  name: tier,
  description: "",
  category: "other",
  surfaces: [],
  version: "1.0.0",
  tier,
  sha256: "",
});

test("Plugins are grouped by category, without the empty ones", () => {
  const listed = (["other", "speakers", "other"] as const).map((category) => ({ category }));
  assert.deepEqual(
    byCategory(listed).map((group) => [group.category, group.listed.length]),
    [
      ["speakers", 1],
      ["other", 2],
    ],
  );
});

test("an update tells how much is downloaded, and a build without a key what to do", () => {
  const release = { version: "2.0.0", notes: "" };
  const installing = (percent: number | null) =>
    describeApp(t, { version: "1.0.0", state: "installing", release, percent });
  assert.equal(installing(null), "Updating to 2.0.0…");
  assert.equal(installing(45), "Updating to 2.0.0… 45%");
  const unconfigured = { version: "1.0.0", state: "unconfigured" } as const;
  assert.match(describeApp(t, unconfigured), /by hand/);
  assert.match(describeCatalog(t, { state: "unconfigured" }), /can’t verify the Store/);
});

const isNew = (app: "unconfigured" | "unchecked" | "latest", catalog: "unconfigured" | "unread") =>
  isUnasked({
    app: { version: "1.0.0", state: app },
    catalog: { state: catalog },
    plugins: [],
    offers: [],
  });

test("the Host is asked once, and never by a build that can verify nothing", () => {
  assert.equal(isNew("unconfigured", "unconfigured"), false);
  assert.equal(isNew("latest", "unread"), true);
  assert.equal(isNew("unchecked", "unconfigured"), true);
});

test("offers are grouped from the most to the least trusted", () => {
  const groups = byTier(
    ["third-party", "official", "third-party"].map((tier) => offer(tier as Tier)),
  );
  assert.deepEqual(
    groups.map(({ tier, offers }) => [tier, offers.length]),
    [
      ["official", 1],
      ["third-party", 2],
    ],
  );
  assert.equal(
    tierOf(t, { tier: "third-party", isSideloaded: true }),
    "Third-party · Not from the Store",
  );
  assert.equal(tierOf(t, { tier: "built-in", isSideloaded: false }), "Built-in");
});

test("what is sent to the cloud is told before a person allows it", () => {
  const cloud: Capability = { "call-cloud": ["/v1/typo/check"] };
  assert.equal(
    describe(t, cloud, unchanged),
    "Send text of this Script to the viiiv Cloud with your account (/v1/typo/check). Guests who can edit this Script can use it too",
  );
  assert.match(partsOf(t, cloud, unchanged).detail, /^Guests who can edit/);
});

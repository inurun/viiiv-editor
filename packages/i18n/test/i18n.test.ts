import assert from "node:assert/strict";
import { afterEach, test } from "node:test";

import {
  currentWords,
  englishOf,
  everywhere,
  LOCALES,
  localeOf,
  setLanguage,
  setPreferred,
  subscribeLanguage,
  textOf,
  wordsOf,
} from "../src/index.ts";
import { CATALOGS } from "../src/words.ts";

const JAPANESE = /[ぁ-んァ-ヶ一-龠：（]/;
// The same in every language.
const SHARED = ["count"];

function entriesOf(catalog: object, path = ""): [string, unknown][] {
  return Object.entries(catalog).flatMap(([key, value]) =>
    typeof value === "object" && value !== null
      ? entriesOf(value, `${path}${key}.`)
      : [[`${path}${key}`, value] as [string, unknown]],
  );
}

// What a person reads, with `7` for everything that the app puts into it.
function sampleOf(entry: unknown): string {
  if (typeof entry !== "function") return entry as string;
  const isList = String(entry).includes(".join(");
  return entry(...Array.from({ length: entry.length }, () => (isList ? ["7", "7"] : "7")));
}

afterEach(() => {
  setLanguage("system");
  setPreferred([]);
});

const shapeOf = (catalog: object) =>
  entriesOf(catalog).map(([key, value]) =>
    typeof value === "function" ? `${key}(${value.length})` : key,
  );

for (const locale of LOCALES) {
  test(`the catalog of ${locale} has every text and no other`, () => {
    assert.deepEqual(shapeOf(CATALOGS[locale]), shapeOf(CATALOGS.en));
  });

  test(`no text of ${locale} is missing or uses only a part of what it gets`, () => {
    for (const [key, entry] of entriesOf(CATALOGS[locale])) {
      const text = sampleOf(entry);
      assert.notEqual(text.trim(), "", key);
      const used = text.split("7").length - 1;
      if (typeof entry === "function") assert.ok(used >= entry.length, key);
    }
  });
}

test("English has no Japanese, and nothing is left in English in Japanese", () => {
  for (const [key, entry] of entriesOf(CATALOGS.en))
    assert.doesNotMatch(sampleOf(entry), JAPANESE, key);
  for (const [key, entry] of entriesOf(CATALOGS.ja)) {
    if (SHARED.includes(key) || key === "list") continue;
    assert.match(sampleOf(entry), JAPANESE, key);
  }
});

test("English counts in the singular and the plural", () => {
  const t = wordsOf("en");
  assert.equal(t.lines(1), "1 line");
  assert.equal(t.lines(0), "0 lines");
  assert.equal(t.lines(50_000), "50,000 lines");
  assert.equal(wordsOf("ja").lines(50_000), "50,000 行");
});

test("the system decides unless a person chooses, and English is for all others", () => {
  assert.equal(localeOf("system", ["ja-JP", "en-US"]), "ja");
  assert.equal(localeOf("system", ["fr-FR", "ja"]), "ja");
  assert.equal(localeOf("system", ["fr-FR"]), "en");
  assert.equal(localeOf("system", ["jam"]), "en");
  assert.equal(localeOf("system", []), "en");
  assert.equal(localeOf("en", ["ja-JP"]), "en");
});

test("whoever shows a text hears of another language at once", () => {
  const heard: string[] = [];
  const stop = subscribeLanguage(() => heard.push(currentWords().locale));
  setPreferred(["ja-JP"]);
  setLanguage("en");
  setLanguage("system");
  stop();
  setLanguage("en");
  assert.deepEqual(heard, ["ja", "en", "ja"]);
});

test("a text shows itself in the language of each reader, or else in English", () => {
  const text = { en: "Line", ja: "行", fr: "Ligne" };
  assert.equal(wordsOf("ja").say(text), "行");
  assert.equal(wordsOf("en").say(text), "Line");
  assert.equal(wordsOf("ja").say({ en: "Only English" }), "Only English");
  assert.equal(wordsOf("ja").say("Name"), "Name");
  assert.equal(englishOf(everywhere((t) => t.lines(2))), "2 lines");
  assert.deepEqual(
    everywhere((t) => t.close),
    { en: "Close", ja: "閉じる" },
  );
});

test("what is thrown keeps its languages, and what nobody knows keeps its words", () => {
  const t = wordsOf("ja");
  assert.equal(t.why({ en: "gone", ja: "ありません" }), "ありません");
  assert.equal(t.why("plain"), "plain");
  assert.equal(t.why(new Error("broken")), "broken");
  assert.deepEqual(textOf({ code: 1 }), "[object Object]");
  assert.equal(textOf(null), "null");
});

test("days and hours follow the language", () => {
  const now = new Date(2026, 5, 15, 12);
  const [en, ja] = [wordsOf("en"), wordsOf("ja")];
  assert.equal(en.day(now.getTime(), now), "Today");
  assert.equal(ja.day(now.getTime(), now), "今日");
  assert.equal(en.day(new Date(2026, 4, 3).getTime(), now), "May 3");
  assert.equal(ja.day(new Date(2026, 4, 3).getTime(), now), "5月3日");
  assert.equal(en.day(new Date(2025, 4, 3).getTime(), now), "May 3, 2025");
  assert.equal(ja.day(new Date(2025, 4, 3).getTime(), now), "2025/05/03");
  assert.equal(en.clock(new Date(2026, 4, 3, 18, 5).getTime()), "18:05");
});

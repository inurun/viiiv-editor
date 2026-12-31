import assert from "node:assert/strict";
import { test } from "node:test";

import {
  entriesOf,
  guessSpeakers,
  knownSpeaker,
  NEW_SPEAKER,
  NOT_SPEAKER,
  parsePasted,
} from "../src/paste.ts";

const cast = [
  { value: "z", label: "ずんだもん" },
  { value: "t", label: "つくよみちゃん" },
];

test("names in front of the lines become speakers", () => {
  const pasted = parsePasted(
    "# 虹\nずんだもん：雨のあと\r\nつくよみ「どこ？」\n\n先生\t42 度です\n続き",
  );
  const choices = guessSpeakers(pasted, cast);
  assert.deepEqual(
    [...choices],
    [
      ["ずんだもん", knownSpeaker("z")],
      ["つくよみ", knownSpeaker("t")],
      ["先生", NEW_SPEAKER],
    ],
  );
  assert.deepEqual(entriesOf(pasted, new Map([...choices, ["先生", NOT_SPEAKER]])), [
    { kind: "section", text: "虹" },
    { kind: "line", text: "雨のあと", speaker: "z" },
    { kind: "line", text: "どこ？", speaker: "t" },
    { kind: "line", text: "先生\t42 度です" },
    { kind: "line", text: "続き" },
  ]);
});

test("a colon in the text is no name", () => {
  const texts = ["10:30 に集合", "https://example.com", "注意: 足元", "普通の行", "次の行"];
  const pasted = parsePasted(texts.join("\n"));
  const choices = guessSpeakers(pasted, cast);
  assert.deepEqual([...choices], [["注意", NOT_SPEAKER]]);
  assert.deepEqual(
    entriesOf(pasted, choices).map(({ text }) => text),
    texts,
  );
});

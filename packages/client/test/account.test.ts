import assert from "node:assert/strict";
import { test } from "node:test";

import { wordsOf } from "@viiiv/i18n";

import { describeProblem } from "../src/account.ts";

test("codes of the Host become words, and words stay as they are", () => {
  const t = wordsOf("en");
  assert.match(describeProblem(t, "sign_in_denied"), /denied/);
  assert.equal(describeProblem(t, "a_new_code"), "Something went wrong (a_new_code)");
  assert.equal(describeProblem(t, "constructor"), "Something went wrong (constructor)");
  assert.equal(describeProblem(t, "Not connected to the PC"), "Not connected to the PC");
  assert.equal(describeProblem(wordsOf("ja"), "signed_out"), "ログインしていません");
  assert.equal(describeProblem(wordsOf("ja"), { en: "gone", ja: "ありません" }), "ありません");
});

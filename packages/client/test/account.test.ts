import assert from "node:assert/strict";
import { test } from "node:test";

import { describeProblem } from "../src/account.ts";

test("codes of the Host become words, and words stay as they are", () => {
  assert.match(describeProblem("sign_in_denied"), /取り消されました/);
  assert.equal(describeProblem("a_new_code"), "うまくいきませんでした（a_new_code）");
  assert.equal(describeProblem("constructor"), "うまくいきませんでした（constructor）");
  assert.equal(describeProblem("PC に接続していません"), "PC に接続していません");
});

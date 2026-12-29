import assert from "node:assert/strict";
import { test } from "node:test";

import { describeProblem } from "../src/account.ts";

test("codes of the Host become words, and words stay as they are", () => {
  assert.match(describeProblem("sign_in_denied"), /denied/);
  assert.equal(describeProblem("a_new_code"), "Something went wrong (a_new_code)");
  assert.equal(describeProblem("constructor"), "Something went wrong (constructor)");
  assert.equal(describeProblem("Not connected to the PC"), "Not connected to the PC");
});

import assert from "node:assert/strict";
import { test } from "node:test";

import { englishOf, textOf } from "@viiiv/i18n";
import { createManager } from "../src/manager.ts";

const outcome = (action: Promise<void>) =>
  action.then(
    () => "done",
    (reason) => englishOf(textOf(reason)),
  );

test("an action ends once, with its own answer or the end of the connection", async () => {
  const sent: unknown[] = [];
  let isOnline = true;
  const { manager, receive, failAll } = createManager(
    (message) => sent.push(message),
    () => isOnline,
  );
  const first = outcome(manager.remove("a"));
  const second = outcome(manager.enable("b", false));
  const third = outcome(manager.updateApp("1.0.0"));
  assert.deepEqual(sent, [
    { type: "manage", id: 1, action: { type: "remove", plugin: "a" } },
    { type: "manage", id: 2, action: { type: "enable", plugin: "b", isEnabled: false } },
    { type: "manage", id: 3, action: { type: "updateApp", version: "1.0.0" } },
  ]);
  receive(2, null);
  receive(1, "no");
  receive(9, null);
  isOnline = false;
  failAll("lost");
  receive(3, null);
  assert.deepEqual(await Promise.all([first, second, third]), ["no", "done", "lost"]);
  assert.match(await outcome(manager.refresh()), /Not connected/);
  assert.equal(sent.length, 3);
});

test("a sign-in on this device starts with a page of the Host", async () => {
  const { accountManager, receive } = createManager(
    () => {},
    () => true,
  );
  const page = accountManager.startSignInOnDevice();
  receive(1, null, "https://auth.example/");
  assert.equal(await page, "https://auth.example/");
  const refused = accountManager.startSignInOnDevice();
  receive(2, "already_signed_in");
  await assert.rejects(refused, (reason) => reason === "already_signed_in");
});

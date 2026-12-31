import assert from "node:assert/strict";
import { test } from "node:test";

import { englishOf, type Text } from "@viiiv/i18n";

import { createArtifacts, MAX_ASSET_BYTES } from "../src/artifacts.ts";

const PART = 10;

function start() {
  const asked: { id: number; offset: number }[] = [];
  const artifacts = createArtifacts((message) => asked.push(message as (typeof asked)[number]));
  function answer(total: number) {
    const { id, offset } = asked.shift()!;
    const message = new Uint8Array(8 + Math.min(PART, total - offset));
    const view = new DataView(message.buffer);
    view.setUint32(0, id);
    view.setUint32(4, total);
    artifacts.receive(message);
    return new Promise((resolve) => setImmediate(resolve));
  }
  return { artifacts, asked, answer };
}

test("a file that has grown too large since it was listed is not loaded", async () => {
  const { artifacts, asked, answer } = start();
  const refused = assert.rejects(artifacts.loadAsset("a", "b.png"), (reason) =>
    /too large/.test(englishOf(reason as Text)),
  );
  await answer(MAX_ASSET_BYTES + 1);
  await refused;
  assert.equal(asked.length, 0);
});

test("nothing more is asked for once nobody waits for the file", async () => {
  const { artifacts, asked, answer } = start();
  const closing = new AbortController();
  const stopped = assert.rejects(artifacts.loadAsset("a", "b.png", closing.signal));
  await answer(1_000);
  assert.equal(asked.length, 4);
  await answer(1_000);
  assert.equal(asked.length, 4);
  closing.abort();
  while (asked.length > 0) await answer(1_000);
  await stopped;

  const whole = artifacts.loadAsset("a", "b.png");
  await answer(25);
  while (asked.length > 0) await answer(25);
  assert.equal((await whole).length, 25);
});

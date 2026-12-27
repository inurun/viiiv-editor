import assert from "node:assert/strict";
import { test } from "node:test";

import { startHandshake } from "../src/noise.ts";
import vectors from "./noise-vectors.json" with { type: "json" };

const fromHex = (hex: string) => new Uint8Array(Buffer.from(hex, "hex"));
const toHex = (bytes: Uint8Array) => Buffer.from(bytes).toString("hex");

function start(vector: (typeof vectors)[number], payload: string) {
  const [secret] = vector.init_psks ?? [];
  return startHandshake({
    hostKey: fromHex(vector.init_remote_static),
    deviceKey: fromHex(vector.init_static),
    secret: secret === undefined ? null : fromHex(secret),
    ephemeral: fromHex(vector.init_ephemeral),
    prologue: fromHex(vector.init_prologue),
    payload: fromHex(payload),
  });
}

for (const vector of vectors) {
  const [greeting, reply, ...rest] = vector.messages;

  test(`${vector.protocol_name} matches the published test vector`, () => {
    const { message, finish } = start(vector, greeting!.payload);
    assert.equal(toHex(message), greeting!.ciphertext);
    const { payload, transport } = finish(fromHex(reply!.ciphertext));
    assert.equal(toHex(payload), reply!.payload);
    rest.forEach(({ payload: text, ciphertext }, at) => {
      if (at % 2 === 0) assert.equal(toHex(transport.seal(fromHex(text))), ciphertext);
      else assert.equal(toHex(transport.open(fromHex(ciphertext))), text);
    });
  });

  test(`${vector.protocol_name} refuses every changed reply`, () => {
    const intact = fromHex(reply!.ciphertext);
    for (const at of [0, 31, 32, intact.length - 1]) {
      const changed = intact.slice();
      changed[at]! ^= 1;
      assert.throws(() => start(vector, greeting!.payload).finish(changed));
    }
    assert.throws(() => start(vector, greeting!.payload).finish(intact.subarray(0, 40)));
  });
}

import assert from "node:assert/strict";
import { test } from "node:test";

import { toBase64Url } from "../src/bytes.ts";
import { PairingCodeError, readPairingCode } from "../src/pairing.ts";

const RELAY = "wss://relay.example.com";
const random = (length: number) => new Uint8Array(length).fill(9);

const key = (byte: number) => toBase64Url(new Uint8Array(32).fill(byte));

function code(relay: string) {
  const keys = [1, 2, 3].flatMap((byte) => Array.from({ length: 32 }, () => byte));
  return `viiiv1:${toBase64Url(Uint8Array.from([...keys, ...Buffer.from(relay)]))}`;
}

test("a pairing code gives the Relay, the keys and a new key of the device", () => {
  const expected = { relay: RELAY, hostKey: key(1), secret: key(2), room: key(3) };
  // Text that is copied by hand may be broken into lines.
  const broken = ` ${code(RELAY).slice(0, 40)}\n${code(RELAY).slice(40)} `;
  for (const text of [code(RELAY), broken]) {
    assert.deepEqual(readPairingCode(text, random), { ...expected, deviceKey: key(9) });
  }
});

test("anything else is refused", () => {
  const others = ["", "viiiv1:", "viiiv1:abc", "https://example.com", code(""), code("https://a")];
  for (const text of [...others, code("wss://a/b"), code("wss://a@b"), code(RELAY).slice(0, 80)]) {
    assert.throws(() => readPairingCode(text, random), PairingCodeError, text);
  }
});

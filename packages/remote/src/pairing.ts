import { everywhere } from "@viiiv/i18n";

import { fromBase64Url, toBase64Url, type Bytes } from "./bytes.ts";

const KEY_BYTES = 32;

export type Random = (length: number) => Uint8Array;

// What a device keeps about one Host. It holds the private key of the device.
export type Pairing = {
  relay: string;
  room: string;
  hostKey: string;
  deviceKey: string;
  // From the pairing code. It is kept until the Host has confirmed the pairing.
  secret: string | null;
};

// Throws the text of what is wrong with it.
export function readPairingCode(code: string, random: Random): Pairing {
  const [, encoded] = /^viiiv1:([\w-]+)$/.exec(code.replaceAll(/\s/g, "")) ?? [];
  let bytes: Bytes;
  try {
    bytes = fromBase64Url(encoded ?? "");
  } catch {
    throw everywhere((t) => t.remote.damagedCode);
  }
  const part = (at: number) => bytes.subarray(at * KEY_BYTES, (at + 1) * KEY_BYTES);
  const relay = new TextDecoder().decode(bytes.subarray(3 * KEY_BYTES));
  if (!/^wss?:\/\/[^/?#@\s]+$/.test(relay)) {
    throw everywhere((t) => t.remote.unknownCode);
  }
  return {
    relay,
    hostKey: toBase64Url(part(0)),
    secret: toBase64Url(part(1)),
    room: toBase64Url(part(2)),
    deviceKey: toBase64Url(random(KEY_BYTES)),
  };
}

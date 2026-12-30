import { concat, EMPTY, fromBase64Url } from "./bytes.ts";
import { startHandshake, type Transport } from "./noise.ts";
import type { Pairing, Random } from "./pairing.ts";

const PROLOGUE = new TextEncoder().encode("viiiv remote 3");
const PAIR = 1;
const CONNECT = 2;

const MORE = 0;
const END_OF_JSON = 1;
const END_OF_BYTES = 2;
const FRAGMENT_BYTES = 16 * 1024;
const MAX_MESSAGE_BYTES = 16 * 1024 * 1024;
// The Host ends the connection at 1 MiB. The rest is for what grows when a request is repeated.
export const MAX_REQUEST_BYTES = 1024 * 1024 - 4 * 1024;

export const encode = (message: unknown) => new TextEncoder().encode(JSON.stringify(message));

export type Received = { json: unknown } | { bytes: Uint8Array };

export function greet({ hostKey, deviceKey, secret }: Pairing, random: Random) {
  const { message, finish } = startHandshake({
    hostKey: fromBase64Url(hostKey),
    deviceKey: fromBase64Url(deviceKey),
    secret: secret === null ? null : fromBase64Url(secret),
    ephemeral: random(32),
    prologue: PROLOGUE,
  });
  return {
    greeting: concat(Uint8Array.of(secret === null ? CONNECT : PAIR), message),
    accept: (reply: Uint8Array) => createChannel(finish(reply).transport),
  };
}

function createChannel({ seal, open }: Transport) {
  let parts: Uint8Array[] = [];
  let length = 0;

  return {
    seal(message: unknown) {
      const bytes = encode(message);
      const frames: Uint8Array<ArrayBuffer>[] = [];
      for (let at = 0; at < bytes.length; at += FRAGMENT_BYTES) {
        const isLast = at + FRAGMENT_BYTES >= bytes.length;
        const kind = Uint8Array.of(isLast ? END_OF_JSON : MORE);
        frames.push(concat(seal(concat(kind, bytes.subarray(at, at + FRAGMENT_BYTES)))));
      }
      return frames;
    },
    // Null while more fragments follow. Throws if a frame was changed, repeated, lost or reordered.
    open(frame: Uint8Array): Received | null {
      const fragment = open(frame);
      const kind = fragment[0];
      parts.push(fragment.subarray(1));
      length += fragment.length - 1;
      if (length > MAX_MESSAGE_BYTES) throw new Error("the message is too long");
      if (kind === MORE) return null;
      const message = parts.length === 1 ? (parts[0] ?? EMPTY) : concat(...parts);
      parts = [];
      length = 0;
      if (kind === END_OF_BYTES) return { bytes: message };
      if (kind === END_OF_JSON) return { json: JSON.parse(new TextDecoder().decode(message)) };
      throw new Error("unknown kind of message");
    },
  };
}

export type Channel = ReturnType<typeof createChannel>;

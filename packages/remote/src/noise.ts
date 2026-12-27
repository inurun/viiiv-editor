import { chacha20poly1305 } from "@noble/ciphers/chacha.js";
import { x25519 } from "@noble/curves/ed25519.js";
import { hmac } from "@noble/hashes/hmac.js";
import { sha256 } from "@noble/hashes/sha2.js";

import { concat, EMPTY } from "./bytes.ts";

// The initiator of Noise_IK and Noise_IKpsk2 with 25519, ChaChaPoly and SHA256, written along
// https://noiseprotocol.org/noise.html (revision 34) and checked against its published test vectors.

const KEY_BYTES = 32;
const TAG_BYTES = 16;
const NONCE_BYTES = 12;

type Cipher = {
  seal: (plaintext: Uint8Array, data?: Uint8Array) => Uint8Array;
  open: (ciphertext: Uint8Array, data?: Uint8Array) => Uint8Array;
};

export type Transport = { seal: Cipher["seal"]; open: Cipher["open"] };

function createCipher(key: Uint8Array): Cipher {
  let count = 0;
  const cipher = (data: Uint8Array) => {
    const nonce = new Uint8Array(NONCE_BYTES);
    new DataView(nonce.buffer).setBigUint64(4, BigInt(count), true);
    return chacha20poly1305(key, nonce, data);
  };
  // A failed operation must not use up a nonce.
  return {
    seal(plaintext, data = EMPTY) {
      const ciphertext = cipher(data).encrypt(plaintext);
      count++;
      return ciphertext;
    },
    open(ciphertext, data = EMPTY) {
      const plaintext = cipher(data).decrypt(ciphertext);
      count++;
      return plaintext;
    },
  };
}

function expand(chain: Uint8Array, input: Uint8Array) {
  const key = hmac(sha256, chain, input);
  const first = hmac(sha256, key, Uint8Array.of(1));
  const second = hmac(sha256, key, concat(first, Uint8Array.of(2)));
  const third = hmac(sha256, key, concat(second, Uint8Array.of(3)));
  return [first, second, third] as const;
}

function createSymmetric(protocol: string) {
  const name = new TextEncoder().encode(protocol);
  let hash: Uint8Array =
    name.length <= KEY_BYTES ? concat(name, new Uint8Array(KEY_BYTES - name.length)) : sha256(name);
  let chain = hash;
  let cipher: Cipher | null = null;

  const mixHash = (data: Uint8Array) => {
    hash = sha256(concat(hash, data));
  };
  return {
    mixHash,
    mixKey(input: Uint8Array) {
      const [next, key] = expand(chain, input);
      chain = next;
      cipher = createCipher(key);
    },
    mixKeyAndHash(input: Uint8Array) {
      const [next, data, key] = expand(chain, input);
      chain = next;
      mixHash(data);
      cipher = createCipher(key);
    },
    seal(plaintext: Uint8Array) {
      const ciphertext = cipher ? cipher.seal(plaintext, hash) : plaintext;
      mixHash(ciphertext);
      return ciphertext;
    },
    open(ciphertext: Uint8Array) {
      const plaintext = cipher ? cipher.open(ciphertext, hash) : ciphertext;
      mixHash(ciphertext);
      return plaintext;
    },
    split(): Transport {
      const [outgoing, incoming] = expand(chain, EMPTY);
      return { seal: createCipher(outgoing).seal, open: createCipher(incoming).open };
    },
  };
}

export function startHandshake({
  hostKey,
  deviceKey,
  secret,
  ephemeral,
  prologue,
  payload = EMPTY,
}: {
  hostKey: Uint8Array;
  deviceKey: Uint8Array;
  secret: Uint8Array | null;
  // A fresh random key for every handshake.
  ephemeral: Uint8Array;
  prologue: Uint8Array;
  payload?: Uint8Array;
}) {
  const pattern = secret ? "IKpsk2" : "IK";
  const state = createSymmetric(`Noise_${pattern}_25519_ChaChaPoly_SHA256`);
  state.mixHash(prologue);
  state.mixHash(hostKey);

  const mixEphemeral = (key: Uint8Array) => {
    state.mixHash(key);
    if (secret) state.mixKey(key);
  };

  const ephemeralPublic = x25519.getPublicKey(ephemeral);
  mixEphemeral(ephemeralPublic);
  state.mixKey(x25519.getSharedSecret(ephemeral, hostKey));
  const sealedKey = state.seal(x25519.getPublicKey(deviceKey));
  state.mixKey(x25519.getSharedSecret(deviceKey, hostKey));
  const message = concat(ephemeralPublic, sealedKey, state.seal(payload));

  // Throws unless the reply comes from the holder of `hostKey`, and of `secret` if there is one.
  function finish(reply: Uint8Array) {
    if (reply.length < KEY_BYTES + TAG_BYTES) throw new Error("the reply is too short");
    const hostEphemeral = reply.subarray(0, KEY_BYTES);
    mixEphemeral(hostEphemeral);
    state.mixKey(x25519.getSharedSecret(ephemeral, hostEphemeral));
    state.mixKey(x25519.getSharedSecret(deviceKey, hostEphemeral));
    if (secret) state.mixKeyAndHash(secret);
    return { payload: state.open(reply.subarray(KEY_BYTES)), transport: state.split() };
  }

  return { message, finish };
}

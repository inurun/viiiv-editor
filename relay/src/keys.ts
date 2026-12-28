const FRESH_MS = 10 * 60_000;
// The keys outlive a server that is briefly down, but not a key that was withdrawn long ago.
const USABLE_MS = 60 * 60_000;
const RETRY_MS = 30_000;
const FETCH_LIMIT_MS = 5_000;
const KEY_CHARS = 43;

export class KeysUnavailable extends Error {}

export type Keys = ReturnType<typeof createKeys>;

async function read(url: string, load: (url: string) => Promise<Response>) {
  const response = await load(url);
  if (!response.ok) throw new Error(`${response.status}`);
  const { keys } = (await response.json()) as { keys: JsonWebKey[] };
  const usable = keys.filter(
    ({ kty, crv, alg, use, x }) =>
      kty === "OKP" &&
      crv === "Ed25519" &&
      (alg ?? "EdDSA") === "EdDSA" &&
      (use ?? "sig") === "sig" &&
      x?.length === KEY_CHARS,
  );
  return new Map(
    await Promise.all(
      usable.map(async (jwk) => {
        const { kty, crv, x } = jwk;
        const key = await crypto.subtle.importKey(
          "jwk",
          { kty: kty!, crv: crv!, x: x! },
          "Ed25519",
          false,
          ["verify"],
        );
        return [(jwk as { kid?: unknown }).kid, key] as const;
      }),
    ),
  );
}

const load = (url: string) => fetch(url, { signal: AbortSignal.timeout(FETCH_LIMIT_MS) });

// The public keys that `url` publishes. A request cannot wait for the fetch of another one in Workers,
// so requests that come together may each ask.
export function createKeys(url: string, now = () => Date.now(), fetchKeys = load) {
  let keys = new Map<unknown, CryptoKey>();
  let readAt = -Infinity;
  let askedAt = -Infinity;
  return async (kid: string) => {
    const known = keys.get(kid);
    if (known && now() - readAt < FRESH_MS) return known;
    // Anybody can name a key that does not exist.
    if (now() - askedAt >= RETRY_MS) {
      try {
        keys = await read(url, fetchKeys);
        readAt = now();
      } catch (error) {
        console.error("keys not read", error);
      }
      askedAt = now();
    }
    if (now() - readAt >= USABLE_MS) throw new KeysUnavailable();
    return keys.get(kid);
  };
}

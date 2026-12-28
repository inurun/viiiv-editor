import { createKeys, KeysUnavailable, type Keys } from "./keys.ts";

// Without AUTH_JWKS_URL, the Relay asks nobody for an account.
export type AuthEnv = { AUTH_JWKS_URL?: string; AUTH_ISSUER?: string; AUTH_AUDIENCE?: string };

type Expected = { issuer?: string | undefined; audience?: string | undefined };

// Browsers can set no other header of a WebSocket, and a URL ends up in logs.
export const PROTOCOL = "viiiv.relay.v1";
const TOKEN_PREFIX = "viiiv.jwt.";
const JWT = /^([\w-]+)\.([\w-]+)\.([\w-]+)$/;
const USER = /^[\x21-\x7e]{1,128}$/;
const MAX_TOKEN_CHARS = 4_096;
const SIGNATURE_BYTES = 64;
const CLOCK_SKEW_SECONDS = 60;

const protocolsOf = (request: Request) =>
  (request.headers.get("Sec-WebSocket-Protocol") ?? "").split(",").map((offer) => offer.trim());

export const speaksProtocol = (request: Request) => protocolsOf(request).includes(PROTOCOL);

export function tokenOf(request: Request) {
  const offer = protocolsOf(request).find((name) => name.startsWith(TOKEN_PREFIX));
  return offer?.slice(TOKEN_PREFIX.length);
}

const decode = (text: string) => Uint8Array.fromBase64(text, { alphabet: "base64url" });

function parse(text: string) {
  const value: unknown = JSON.parse(new TextDecoder().decode(decode(text)));
  if (typeof value !== "object" || value === null) throw new TypeError("not an object");
  return value as Record<string, unknown>;
}

// The user that the token was made for, or null for every token that is not valid now.
export async function verify(
  token: string,
  keys: Keys,
  { issuer, audience }: Expected,
  nowSeconds = Date.now() / 1_000,
) {
  const [, head, body, seal] = (token.length <= MAX_TOKEN_CHARS && JWT.exec(token)) || [];
  if (head === undefined || body === undefined || seal === undefined) return null;
  try {
    const { alg, kid } = parse(head);
    const signature = decode(seal);
    if (alg !== "EdDSA" || typeof kid !== "string") return null;
    if (signature.byteLength !== SIGNATURE_BYTES) return null;
    const key = await keys(kid);
    const signed = new TextEncoder().encode(`${head}.${body}`);
    if (!key || !(await crypto.subtle.verify("Ed25519", key, signature, signed))) return null;
    const { sub, exp, iat, nbf, iss, aud } = parse(body);
    const isPast = (time: unknown) =>
      time === undefined || (typeof time === "number" && time <= nowSeconds + CLOCK_SKEW_SECONDS);
    if (typeof exp !== "number" || exp <= nowSeconds) return null;
    if (!isPast(iat) || !isPast(nbf)) return null;
    if (issuer && iss !== issuer) return null;
    if (audience && ![aud].flat().includes(audience)) return null;
    return typeof sub === "string" && USER.test(sub) ? sub : null;
  } catch (error) {
    if (error instanceof KeysUnavailable) throw error;
    return null;
  }
}

let known: { url: string; keys: Keys } | undefined;

export function verifyWith(env: AuthEnv & { AUTH_JWKS_URL: string }, token: string) {
  const url = env.AUTH_JWKS_URL;
  if (known?.url !== url) known = { url, keys: createKeys(url) };
  return verify(token, known.keys, { issuer: env.AUTH_ISSUER, audience: env.AUTH_AUDIENCE });
}

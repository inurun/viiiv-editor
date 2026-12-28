import { generateKeyPairSync, randomUUID, sign, type KeyObject } from "node:crypto";
import { createServer, type RequestListener } from "node:http";
import type { AddressInfo } from "node:net";

export const AUDIENCE = "viiiv-relay";
export const ISSUER = "https://issuer.example";

const encode = (value: unknown) => Buffer.from(JSON.stringify(value)).toString("base64url");
const seconds = () => Math.floor(Date.now() / 1_000);

export function createKey(kid: string = randomUUID()) {
  const { publicKey, privateKey } = generateKeyPairSync("ed25519");
  return {
    kid,
    privateKey,
    jwk: { ...publicKey.export({ format: "jwk" }), kid, alg: "EdDSA", use: "sig" },
  };
}

export type Key = { kid: string; privateKey: KeyObject };

export function issue(key: Key, claims: Record<string, unknown> = {}, header = {}) {
  const now = seconds();
  const common = { iss: ISSUER, aud: AUDIENCE, sub: "user", plan: "free" };
  const head = encode({ alg: "EdDSA", typ: "JWT", kid: key.kid, ...header });
  const body = encode({ ...common, iat: now, exp: now + 900, ...claims });
  const seal = sign(null, Buffer.from(`${head}.${body}`), key.privateKey);
  return `${head}.${body}.${seal.toString("base64url")}`;
}

export async function listenLocally(answer: RequestListener) {
  const server = createServer(answer);
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  const { port } = server.address() as AddressInfo;
  return { url: `http://127.0.0.1:${port}`, close: () => server.close() };
}

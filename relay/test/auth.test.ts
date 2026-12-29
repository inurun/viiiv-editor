import assert from "node:assert/strict";
import { test } from "node:test";

import { tokenOf, verify } from "../src/auth.ts";
import { createKeys, KeysUnavailable } from "../src/keys.ts";
import { AUDIENCE, createKey, issue, ISSUER } from "./issuer.ts";

const key = createKey();
const MINUTE = 60_000;
const expected = { issuer: ISSUER, audience: AUDIENCE };

function published(...first: ReturnType<typeof createKey>[]) {
  const server = { keys: first.map(({ jwk }) => jwk as object), isDown: false, asked: 0, now: 0 };
  const load = async () => {
    server.asked++;
    if (server.isDown) throw new Error("down");
    return Response.json({ keys: server.keys });
  };
  const keys = createKeys("", () => server.now, load);
  return { server, keys };
}

const check = (token: string) => verify(token, published(key).keys, expected);

test("a valid token names its user", async () => {
  assert.equal(await check(issue(key, { sub: "a" })), "a");
  assert.equal(await check(issue(key, { aud: ["other", AUDIENCE] })), "user");
  assert.equal(await check(issue(key, { nbf: Math.floor(Date.now() / 1_000) })), "user");
  const elsewhere = issue(key, { iss: "https://other.example", aud: "other" });
  assert.equal(await check(elsewhere), null);
  const there = { issuer: "https://other.example", audience: "other" };
  assert.equal(await verify(elsewhere, published(key).keys, there), "user");
});

test("every flaw makes a token worthless", async () => {
  const now = Math.floor(Date.now() / 1_000);
  const valid = issue(key);
  const [head, body, seal] = valid.split(".") as [string, string, string];
  const other = issue(key, { sub: "admin" }).split(".")[1];
  const flawed = {
    expired: issue(key, { exp: now - 1 }),
    "without an end": issue(key, { exp: undefined }),
    "with an end that is a text": issue(key, { exp: `${now + 900}` }),
    "from the future": issue(key, { iat: now + 600 }),
    "that starts later": issue(key, { nbf: now + 600 }),
    "with a start that is a text": issue(key, { nbf: `${now}` }),
    "of another issuer": issue(key, { iss: "https://other.example" }),
    "for another audience": issue(key, { aud: "other" }),
    "for the API": issue(key, { aud: "https://api.viiiv.inurun.work", plan: "pro" }),
    "for the audience of before": issue(key, { aud: "viiiv-relay" }),
    "without a user": issue(key, { sub: undefined }),
    "with an empty user": issue(key, { sub: "" }),
    "with a user that breaks a header": issue(key, { sub: "a\r\nb" }),
    "of another key": issue({ ...createKey(), kid: key.kid }),
    "of an unknown key": issue(createKey()),
    "without a key": issue(key, {}, { kid: undefined }),
    "without a signature": issue(key, {}, { alg: "none" }),
    "of another algorithm": issue(key, {}, { alg: "HS256" }),
    "with another body": `${head}.${other}.${seal}`,
    "with a short signature": `${head}.${body}.${seal.slice(0, -4)}`,
    "with a long signature": `${head}.${body}.${seal}AAAA`,
    "with an empty signature": `${head}.${body}.`,
    "with a part missing": `${head}.${body}`,
    "with a part too many": `${valid}.a`,
    "that is no JSON": `YQ.YQ.${seal}`,
    "that is null": `${Buffer.from("null").toString("base64url")}.${body}.${seal}`,
    "that is too long": issue(key, { more: "a".repeat(5_000) }),
    empty: "",
  };
  assert.equal(await check(valid), "user");
  for (const [flaw, token] of Object.entries(flawed)) {
    // oxlint-disable-next-line no-await-in-loop
    assert.equal(await check(token), null, flaw);
  }
});

test("only Ed25519 keys for signatures are used", async () => {
  for (const change of [{ kty: "EC" }, { crv: "X25519" }, { alg: "RS256" }, { use: "enc" }]) {
    const { server, keys } = published();
    server.keys = [{ ...key.jwk, ...change }];
    // oxlint-disable-next-line no-await-in-loop
    assert.equal(await verify(issue(key), keys, expected), null);
  }
});

test("a broken key does not take the others with it", async () => {
  const { server, keys } = published();
  const broken = [null, "key", { ...key.jwk, x: 1 }, { ...key.jwk, x: "!".repeat(43) }];
  server.keys = [...(broken as object[]), createKey().jwk, key.jwk];
  assert.equal(await verify(issue(key), keys, expected), "user");
});

test("keys are kept for a while, and an unknown one is asked for only now and then", async () => {
  const { server, keys } = published(key);
  const next = createKey();
  assert.ok(await keys(key.kid));
  assert.ok(await keys(key.kid));
  assert.equal(server.asked, 1);

  server.keys = [key.jwk, next.jwk];
  assert.equal(await keys(next.kid), undefined);
  assert.equal(server.asked, 1);
  server.now += MINUTE;
  assert.ok(await keys(next.kid));
  assert.equal(server.asked, 2);

  server.keys = [next.jwk];
  server.now += 11 * MINUTE;
  assert.equal(await keys(key.kid), undefined);
  assert.equal(server.asked, 3);
});

test("known keys outlive a server that is down, but not forever", async () => {
  const { server, keys } = published(key);
  assert.ok(await keys(key.kid));
  server.isDown = true;
  server.now += 30 * MINUTE;
  assert.ok(await keys(key.kid));
  server.now += 30 * MINUTE;
  await assert.rejects(keys(key.kid), KeysUnavailable);
  await assert.rejects(verify(issue(key), keys, expected), KeysUnavailable);
  server.isDown = false;
  server.now += MINUTE;
  assert.ok(await keys(key.kid));
});

test("the token comes only from the offered protocols", () => {
  for (const [name, value, token] of [
    ["Sec-WebSocket-Protocol", "viiiv.relay.v1, viiiv.jwt.a.b.c", "a.b.c"],
    ["Sec-WebSocket-Protocol", "viiiv.relay.v1", undefined],
    ["Authorization", "Bearer a.b.c", undefined],
  ] as const) {
    const headers = { [name]: value };
    const request = new Request("http://relay.example/?token=a", { headers });
    assert.equal(tokenOf(request), token);
  }
});

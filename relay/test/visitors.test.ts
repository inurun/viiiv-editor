import assert from "node:assert/strict";
import { mock, test } from "node:test";

import { mayEnter, networkOf } from "../src/visitors.ts";

const from = (ip?: string) =>
  new Request("http://relay.example/", { headers: ip ? { "CF-Connecting-IP": ip } : {} });

const down = () => Promise.reject(new Error("down"));

test("addresses that one customer can choose from count as one", () => {
  assert.equal(networkOf("192.0.2.1"), "192.0.2.1");
  const network = networkOf("2001:db8:1:2:3:4:5:6");
  assert.equal(networkOf("2001:db8:1:ffff::1"), network);
  assert.equal(networkOf("2001:db8:1::"), network);
  assert.notEqual(networkOf("2001:db8:2::1"), network);
  assert.notEqual(networkOf("2001:db8::1"), network);
});

test("every spelling of an IPv6 network is the same visitor", () => {
  for (const ip of ["2001:db8::1", "2001:db8:0:1::1", "2001:db8:0:1:2:3:4:5", "2001:0DB8:0000::"]) {
    assert.equal(networkOf(ip), "2001:0db8:0000::/48", ip);
  }
  assert.equal(networkOf("2001::2:3:4:5:6:7"), "2001:0000:0002::/48");
  assert.equal(networkOf("::1"), "0000:0000:0000::/48");
});

test("a limiter that is missing or broken keeps nobody out", async () => {
  const limit = mock.fn(async ({ key }: { key: string }) => ({ success: key !== "192.0.2.1" }));
  assert.equal(await mayEnter(from("192.0.2.1"), { RATE_LIMITER: { limit } }), false);
  assert.equal(await mayEnter(from("192.0.2.2"), { RATE_LIMITER: { limit } }), true);
  assert.equal(await mayEnter(from(), { RATE_LIMITER: { limit } }), true);
  assert.equal(limit.mock.calls.at(-1)!.arguments[0].key, "unknown");
  assert.equal(await mayEnter(from("192.0.2.1"), {}), true);

  const report = mock.method(console, "error", () => {});
  assert.equal(await mayEnter(from("192.0.2.1"), { RATE_LIMITER: { limit: down } }), true);
  assert.equal(report.mock.callCount(), 1);
  report.mock.restore();
});

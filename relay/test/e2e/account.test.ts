import assert from "node:assert/strict";
import { after, before, test } from "node:test";

import { englishOf } from "@viiiv/i18n";

import { MAX_ROOMS } from "../../src/limits.ts";
import { startRelay } from "../relay.ts";
import { startCloud } from "./cloud.ts";
import { startHost, until, type Host } from "./host.ts";
import { startPhone } from "./phone.ts";

let cloud: Awaited<ReturnType<typeof startCloud>>;
let relay: Awaited<ReturnType<typeof startRelay>>;
before(async () => {
  cloud = await startCloud();
  relay = await startRelay(cloud.relayVars);
});
after(async () => {
  await relay.close();
  cloud.close();
});

const startOfficial = () =>
  startHost("official", 1, { VIIIV_AUTH_URL: cloud.url, VIIIV_RELAY_URL: relay.url });
const linkOf = async (host: Host) => (await host.view()).link;
const reaches = (host: Host, state: string) =>
  until(async () => (await linkOf(host)).state === state);

async function signIn(host: Host, email: string) {
  const { page } = await host.run<{ page: string }>("sign-in");
  const back = await fetch(cloud.enter(page, email));
  assert.equal(back.status, 200);
}

test("signing in opens the Relay to the Host and its phones, and signing out closes it", async () => {
  const host = await startOfficial();
  const email = "person@example.com";
  try {
    assert.equal((await linkOf(host)).state, "signedOut");
    const { page } = await host.run<{ page: string }>("sign-in");
    const back = cloud.enter(page, email);
    assert.equal((await fetch(back.replace("state=", "state=a"))).status, 404);
    assert.equal((await linkOf(host)).state, "signedOut");
    assert.equal((await fetch(back)).status, 200);
    await reaches(host, "online");

    const phone = startPhone(await host.offer());
    try {
      await phone.ready();
      assert.equal(await phone.edit(1, "through the official Relay"), undefined);
      const { account, accountManager } = phone.host;
      assert.deepEqual(account.get(), { plan: "free", email, isSigningIn: false, problem: null });
      cloud.subscribe(email);
      await accountManager.refresh();
      await until(() => account.get()?.plan === "pro");

      await host.restart();
      await reaches(host, "online");
      await phone.ready();

      const told = JSON.stringify([account.get(), await host.run("account"), await host.view()]);
      assert.ok(cloud.tokens.length >= 6);
      for (const token of cloud.tokens) assert.ok(!told.includes(token));

      await host.run("sign-out");
      await reaches(host, "signedOut");
      await until(() => phone.host.state.get() !== "online");
    } finally {
      phone.host.stop();
    }
  } finally {
    await host.close();
  }
});

test("a phone signs in the PC with its own browser over another Relay", async () => {
  const open = await startRelay();
  const host = await startHost(open.url, 1, {
    VIIIV_AUTH_URL: cloud.url,
    VIIIV_RELAY_URL: relay.url,
  });
  const phone = startPhone(await host.offer());
  try {
    await phone.ready();
    const { account, accountManager } = phone.host;
    const page = await accountManager.startSignInOnDevice();
    await until(() => account.get()?.isSigningIn === true);
    const back = cloud.enter(page, "phone@example.com");
    assert.ok(back.startsWith("work.inurun.viiiv:/oauth/callback?"));
    const wrong = accountManager.finishSignIn(back.replace("state=", "state=a"));
    await assert.rejects(wrong, (reason) => reason === "wrong_return");
    await accountManager.finishSignIn(back);
    await until(() => account.get()?.plan === "free");
    await host.run("relay official");
    await reaches(host, "online");
  } finally {
    phone.host.stop();
    await host.close();
    await open.close();
  }
});

test("a user cannot open more rooms than allowed, but another user still can", async () => {
  const hosts = await Promise.all(Array.from({ length: MAX_ROOMS + 2 }, startOfficial));
  const [other, last, ...first] = hosts as [Host, Host, ...Host[]];
  try {
    for (const host of first) {
      // oxlint-disable-next-line no-await-in-loop
      await signIn(host, "many@example.com");
      // oxlint-disable-next-line no-await-in-loop
      await reaches(host, "online");
    }
    await signIn(last, "many@example.com");
    await reaches(last, "failed");
    assert.match(englishOf((await linkOf(last)).reason!), /no room left/);
    await signIn(other, "other@example.com");
    await reaches(other, "online");
  } finally {
    await Promise.all(hosts.map((host) => host.close()));
  }
});

test("a Relay that asks for accounts refuses a Host that has none to show", async () => {
  const host = await startOfficial();
  try {
    // Under its other name it is not the official one, which would wait for an account.
    await host.run(`relay ${relay.url.replace("127.0.0.1", "localhost")}`);
    await reaches(host, "failed");
    assert.match(englishOf((await linkOf(host)).reason!), /did not accept/);
  } finally {
    await host.close();
  }
});

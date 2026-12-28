import type { Account } from "@viiiv/client";

const ASK_MS = 300;
const CODE = "123456";
const GOOGLE_EMAIL = "google@example.com";

const signedOut = (problem: string | null = null): Account => ({
  plan: "none",
  signIn: null,
  problem,
});
const signedIn = (email: string, plan: "free" | "pro" = "free"): Account => ({
  plan,
  email,
  signIn: null,
  problem: null,
});

let account = signedOut();
let changed = () => {};
let tellRemote = () => {};

export const isSignedIn = () => account.plan !== "none";
export const onSignIn = (listener: () => void) => {
  tellRemote = listener;
};

function set(next: Account) {
  const wasSignedIn = isSignedIn();
  account = next;
  changed();
  if (wasSignedIn !== isSignedIn()) tellRemote();
}

const later = () => new Promise((resolve) => setTimeout(resolve, ASK_MS));

type Args = { email: string; code: string; changed: () => void };

const commands: Record<string, (args: Args) => unknown> = {
  account: () => account,
  watch_account(args) {
    changed = args.changed;
  },
  async start_email({ email }) {
    await later();
    if (!/^\S+@\S+$/.test(email)) throw "invalid_email";
    set({ ...signedOut(), signIn: { type: "code", email } });
  },
  async verify_email({ code }) {
    const { signIn } = account;
    await later();
    if (signIn?.type !== "code" || account.signIn !== signIn) throw "sign_in_canceled";
    if (code !== CODE) throw "invalid_code";
    set(signedIn(signIn.email));
  },
  async start_google() {
    await later();
    const waiting: Account = { ...signedOut(), signIn: { type: "google" } };
    set(waiting);
    // Long enough to cancel it.
    setTimeout(() => account === waiting && set(signedIn(GOOGLE_EMAIL)), 5 * ASK_MS);
  },
  cancel_sign_in: () => set(signedOut()),
  // As if the person had subscribed meanwhile.
  async refresh_account() {
    await later();
    if (account.plan === "none") throw "signed_out";
    set(signedIn(account.email, "pro"));
  },
  async sign_out() {
    await later();
    set(signedOut());
  },
};

// Looks like the account of the Host, but asks no server. The code is always 123456.
export function runAccount(command: string, args: Record<string, unknown> | undefined) {
  const run = commands[command];
  return run && Promise.resolve(run(args as Args)).then((result) => result ?? null);
}

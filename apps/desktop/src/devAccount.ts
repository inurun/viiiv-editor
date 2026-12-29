import type { Account } from "@viiiv/client";

const ASK_MS = 300;
const EMAIL = "person@example.com";
const ACCOUNT_PAGE = "https://auth.viiiv.inurun.work/account";

const signedOut = (problem: string | null = null): Account => ({
  plan: "none",
  isSigningIn: false,
  problem,
});
const signedIn = (email: string, plan: "free" | "pro" = "free"): Account => ({
  plan,
  email,
  isSigningIn: false,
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

type Args = { url: string; changed: () => void };

const commands: Record<string, (args: Args) => unknown> = {
  account: () => account,
  watch_account(args) {
    changed = args.changed;
  },
  async start_sign_in() {
    await later();
    const waiting: Account = { ...signedOut(), isSigningIn: true };
    set(waiting);
    // Long enough to cancel it.
    setTimeout(() => account === waiting && set(signedIn(EMAIL)), 5 * ASK_MS);
  },
  async finish_sign_in({ url }) {
    await later();
    if (!account.isSigningIn) throw "sign_in_canceled";
    if (!/^http:\/\/127\.0\.0\.1:\d+\/callback\?code=/.test(url)) throw "wrong_return";
    set(signedIn(EMAIL));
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
  open_account_page: () => void globalThis.open(ACCOUNT_PAGE, "_blank", "noopener"),
};

// Looks like the account of the Host, but asks no server and opens no browser to sign in.
export function runAccount(command: string, args: Record<string, unknown> | undefined) {
  const run = commands[command];
  return run && Promise.resolve(run(args as Args)).then((result) => result ?? null);
}

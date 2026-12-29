// All that the Host tells about the account. The tokens stay there.
export type Account = {
  // A browser is open for the person, here or on another device.
  isSigningIn: boolean;
  // Why the last sign-in or the session ended by itself.
  problem: string | null;
} & ({ plan: "none" } | { plan: "free" | "pro"; email: string });

// What a person can do with the account. Each rejects with a code for `describeProblem`.
export type AccountManager = {
  // Ends once the browser of the PC opens.
  startSignIn: () => Promise<void>;
  // Takes the URL that the browser went back to.
  finishSignIn: (url: string) => Promise<void>;
  cancelSignIn: () => Promise<void>;
  refresh: () => Promise<void>;
  signOut: () => Promise<void>;
};

export const PLANS: Record<Account["plan"], string> = {
  none: "Signed out",
  free: "Free",
  pro: "Pro",
};

export const SIGN_OUT_NOTE =
  "If you use the official Relay, Mobile and the PC stay disconnected until you sign in again.";

export const RETURN_NOTE =
  "If the browser does not bring you back, copy the sign-in URL from it and paste it here. Don’t give this URL to anyone else.";

const PROBLEMS: Record<string, string> = {
  already_signed_in: "Already signed in",
  browser_not_opened: "Can’t open the browser",
  invalid_grant: "This sign-in has expired. Try again",
  not_saved: "Can’t save the sign-in on this PC",
  not_readable:
    "Can’t read the sign-in saved on this PC. Check the permissions of the file and restart viiiv, or sign in again",
  offline: "Can’t reach the server",
  rate_limit_exceeded: "Too many attempts. Try again later",
  rate_limited: "Too many attempts. Try again later",
  session_ended: "Your sign-in has expired. Sign in again",
  sign_in_canceled: "This sign-in was canceled. Try again",
  sign_in_denied: "The sign-in was denied",
  sign_in_failed: "Couldn’t sign in. Try again",
  sign_in_timeout: "The sign-in took too long. Try again",
  signed_out: "Not signed in",
  subscription_required: "This needs Pro",
  upstream_unavailable: "The server is not available now. Try again later",
  wrong_return: "This URL can’t sign you in. Paste the one from this sign-in",
};

// Other texts already say what is wrong, such as that the PC is out of reach.
export const describeProblem = (problem: unknown) => {
  const text = String(problem);
  if (Object.hasOwn(PROBLEMS, text)) return PROBLEMS[text]!;
  return /^[a-z_]+$/.test(text) ? `Something went wrong (${text})` : text;
};

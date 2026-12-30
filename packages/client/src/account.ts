import type { Words } from "@viiiv/i18n";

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

// Other texts already say what is wrong, such as that the PC is out of reach.
export function describeProblem(t: Words, problem: unknown) {
  const { problems, unknownProblem } = t.account;
  if (typeof problem !== "string") return t.why(problem);
  if (Object.hasOwn(problems, problem)) return problems[problem as keyof typeof problems];
  return /^[a-z_]+$/.test(problem) ? unknownProblem(problem) : problem;
}

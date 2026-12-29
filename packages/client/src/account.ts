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
  none: "未ログイン",
  free: "無料",
  pro: "サブスク",
};

export const SIGN_OUT_NOTE =
  "公式 Relay を使っているときは、もう一度ログインするまで、Mobile と PC の接続が切れます。";

export const RETURN_NOTE =
  "自動で戻らないときは、ブラウザの画面でログイン用の URL をコピーして、ここに貼り付けてください。この URL はほかの人に渡さないでください。";

const PROBLEMS: Record<string, string> = {
  already_signed_in: "すでにログインしています",
  browser_not_opened: "ブラウザを開けません",
  invalid_grant: "ログインの期限が切れています。もう一度やり直してください",
  not_saved: "ログインの状態をこの PC に保存できません",
  not_readable:
    "この PC に保存したログインの状態を読めません。ファイルの権限を確かめて viiiv を起動し直すか、もう一度ログインしてください",
  offline: "サーバーに接続できません",
  rate_limit_exceeded: "回数の上限に達しました。時間をおいてやり直してください",
  rate_limited: "回数の上限に達しました。時間をおいてやり直してください",
  session_ended: "ログインの期限が切れました。もう一度ログインしてください",
  sign_in_canceled: "このログインは取り消されています。もう一度やり直してください",
  sign_in_denied: "ログインが取り消されました",
  sign_in_failed: "ログインできませんでした。もう一度やり直してください",
  sign_in_timeout: "時間内にログインが終わりませんでした。もう一度やり直してください",
  signed_out: "ログインしていません",
  subscription_required: "サブスクが必要です",
  upstream_unavailable: "いまはサーバーを使えません。時間をおいてやり直してください",
  wrong_return:
    "この URL ではログインできません。今回のログインでコピーした URL を貼り付けてください",
};

// Other texts already say what is wrong, such as that the PC is out of reach.
export const describeProblem = (problem: unknown) => {
  const text = String(problem);
  if (Object.hasOwn(PROBLEMS, text)) return PROBLEMS[text]!;
  return /^[a-z_]+$/.test(text) ? `うまくいきませんでした（${text}）` : text;
};

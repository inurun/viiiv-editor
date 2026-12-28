export type SignIn = { type: "code"; email: string } | { type: "google" };

// All that the Host tells about the account. The tokens stay there.
export type Account = {
  // Waits for the person.
  signIn: SignIn | null;
  // Why the last sign-in or the session ended by itself.
  problem: string | null;
} & ({ plan: "none" } | { plan: "free" | "pro"; email: string });

// What a person can do with the account. Each rejects with a code for `describeProblem`.
export type AccountManager = {
  startEmail: (email: string) => Promise<void>;
  verifyEmail: (code: string) => Promise<void>;
  // Ends once the browser of the PC opens.
  startGoogle: () => Promise<void>;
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

const PROBLEMS: Record<string, string> = {
  account_conflict: "このメールアドレスには別の Google アカウントが結び付いています",
  already_signed_in: "すでにログインしています",
  auth_not_configured: "いまはログインを使えません",
  browser_not_opened: "PC のブラウザを開けません",
  email_not_configured: "いまはメールでログインできません",
  email_not_verified:
    "Google がこのメールアドレスを確かめていません。メールのコードを使ってください",
  email_send_failed: "メールを送れません。時間をおいてやり直してください",
  email_sign_in_required:
    "この Google アカウントでは使えません。メールのコードでログインしてください",
  google_auth_failed: "Google でログインできません。もう一度やり直してください",
  google_denied: "Google でのログインが取り消されました",
  google_not_configured: "いまは Google でログインできません",
  google_timeout: "時間内に Google でのログインが終わりませんでした",
  invalid_code: "コードが違うか、期限が切れています",
  invalid_email: "メールアドレスの形が正しくありません",
  invalid_state: "ログインの期限が切れています。もう一度やり直してください",
  not_saved: "ログインの状態をこの PC に保存できません",
  not_readable:
    "この PC に保存したログインの状態を読めません。ファイルの権限を確かめて viiiv を起動し直すか、もう一度ログインしてください",
  offline: "サーバーに接続できません",
  rate_limited: "回数の上限に達しました。時間をおいてやり直してください",
  session_ended: "ログインの期限が切れました。もう一度ログインしてください",
  sign_in_canceled: "このログインは取り消されています。もう一度やり直してください",
  signed_out: "ログインしていません",
};

// Other texts already say what is wrong, such as that the PC is out of reach.
export const describeProblem = (problem: unknown) => {
  const text = String(problem);
  if (Object.hasOwn(PROBLEMS, text)) return PROBLEMS[text]!;
  return /^[a-z_]+$/.test(text) ? `うまくいきませんでした（${text}）` : text;
};

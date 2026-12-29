import { useMutation } from "@tanstack/react-query";
import {
  describeProblem,
  PLANS,
  RETURN_NOTE,
  SIGN_OUT_NOTE,
  useValue,
  type AccountManager,
} from "@viiiv/client";

import { useHost } from "./host";
import { openAccountPage } from "./ipc";

const useAction = () => useMutation({ mutationFn: (run: () => Promise<void>) => run() });

type Action = ReturnType<typeof useAction>;

// `isElsewhere` tells that the Host is on another PC, whose browser opens to sign in.
export function AccountSettings({ isElsewhere = false }: { isElsewhere?: boolean }) {
  const host = useHost();
  const account = useValue(host.account);
  const { accountManager } = host;
  const action = useAction();

  if (!account) return null;
  const { isSigningIn, problem } = account;
  // What a person has just done says more than what happened before.
  const shown = action.error ?? (action.isPending ? null : problem);
  const browser = isElsewhere ? "相手の PC のブラウザ" : "ブラウザ";

  return (
    <details>
      <summary>アカウント（{PLANS[account.plan]}）</summary>
      {account.plan !== "none" ? (
        <>
          <p>{account.email}</p>
          <button
            disabled={action.isPending}
            onClick={() => action.mutate(accountManager.refresh)}
            type="button"
          >
            プランを更新
          </button>
          <button
            disabled={action.isPending}
            onClick={() => action.mutate(openAccountPage)}
            title="全端末のログアウトやアカウントの削除は、ブラウザの画面で行います。"
            type="button"
          >
            アカウントの画面を開く
          </button>
          <button
            disabled={action.isPending}
            onClick={() => action.mutate(accountManager.signOut)}
            title={SIGN_OUT_NOTE}
            type="button"
          >
            ログアウト
          </button>
        </>
      ) : isSigningIn ? (
        <Waiting accountManager={accountManager} action={action} browser={browser} />
      ) : (
        <button
          disabled={action.isPending}
          onClick={() => action.mutate(accountManager.startSignIn)}
          type="button"
        >
          {browser}でログイン
        </button>
      )}
      {shown !== null && <p role="alert">{describeProblem(shown)}</p>}
    </details>
  );
}

type WaitingProps = { action: Action; accountManager: AccountManager; browser: string };

function Waiting({ action, accountManager, browser }: WaitingProps) {
  return (
    <>
      <p>{browser}でログインを続けてください。</p>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          const url = String(new FormData(event.currentTarget).get("url"));
          action.mutate(() => accountManager.finishSignIn(url));
        }}
      >
        <p>{RETURN_NOTE}</p>
        <label>
          ログイン用の URL
          <input autoComplete="off" name="url" required />
        </label>
        <button disabled={action.isPending} type="submit">
          ログイン
        </button>
      </form>
      <button
        disabled={action.isPending}
        onClick={() => action.mutate(accountManager.startSignIn)}
        type="button"
      >
        もう一度ブラウザを開く
      </button>
      <button onClick={() => action.mutate(accountManager.cancelSignIn)} type="button">
        やめる
      </button>
    </>
  );
}

import {
  describeProblem,
  PLANS,
  RETURN_NOTE,
  SIGN_OUT_NOTE,
  useValue,
  type AccountManager,
} from "@viiiv/client";

import { useAction, type Action } from "../action";
import { useHost } from "../host";
import { openAccountPage } from "../ipc";
import { Button } from "../ui/Button";
import { Confirm } from "../ui/Dialog";
import { TextField } from "../ui/Field";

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
    <section aria-label="アカウント">
      <h2>アカウント（{PLANS[account.plan]}）</h2>
      {account.plan !== "none" ? (
        <>
          <p>{account.email}</p>
          <div className="inline">
            <Button
              disabled={action.isPending}
              onClick={() => action.mutate(accountManager.refresh)}
            >
              プランを更新
            </Button>
            <Button disabled={action.isPending} onClick={() => action.mutate(openAccountPage)}>
              アカウントの画面を開く
            </Button>
            <Confirm
              isBusy={action.isPending}
              label="ログアウト"
              note={SIGN_OUT_NOTE}
              run={() => action.mutate(accountManager.signOut)}
            />
          </div>
          <p className="note">全端末のログアウトやアカウントの削除は、ブラウザの画面で行います。</p>
        </>
      ) : isSigningIn ? (
        <Waiting accountManager={accountManager} action={action} browser={browser} />
      ) : (
        <Button
          disabled={action.isPending}
          onClick={() => action.mutate(accountManager.startSignIn)}
        >
          {browser}でログイン
        </Button>
      )}
      {shown !== null && <p role="alert">{describeProblem(shown)}</p>}
    </section>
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
        <TextField label="ログイン用の URL" name="url" required />
        <Button disabled={action.isPending} type="submit">
          ログイン
        </Button>
      </form>
      <Button disabled={action.isPending} onClick={() => action.mutate(accountManager.startSignIn)}>
        もう一度ブラウザを開く
      </Button>
      <Button onClick={() => action.mutate(accountManager.cancelSignIn)} type="button">
        やめる
      </Button>
    </>
  );
}

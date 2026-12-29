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
  const browser = isElsewhere ? "the browser of that PC" : "the browser";

  return (
    <section aria-label="Account">
      <h2>Account ({PLANS[account.plan]})</h2>
      {account.plan !== "none" ? (
        <>
          <p>{account.email}</p>
          <div className="inline">
            <Button
              disabled={action.isPending}
              onClick={() => action.mutate(accountManager.refresh)}
            >
              Refresh plan
            </Button>
            <Button disabled={action.isPending} onClick={() => action.mutate(openAccountPage)}>
              Manage account
            </Button>
            <Confirm
              isBusy={action.isPending}
              label="Sign out"
              note={SIGN_OUT_NOTE}
              run={() => action.mutate(accountManager.signOut)}
            />
          </div>
          <p className="note">Sign out everywhere or delete your account in the browser.</p>
        </>
      ) : isSigningIn ? (
        <Waiting accountManager={accountManager} action={action} browser={browser} />
      ) : (
        <Button
          disabled={action.isPending}
          onClick={() => action.mutate(accountManager.startSignIn)}
        >
          Sign in with {browser}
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
      <p>Continue in {browser}.</p>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          const url = String(new FormData(event.currentTarget).get("url"));
          action.mutate(() => accountManager.finishSignIn(url));
        }}
      >
        <p>{RETURN_NOTE}</p>
        <TextField label="Sign-in URL" name="url" required />
        <Button disabled={action.isPending} type="submit">
          Sign in
        </Button>
      </form>
      <Button disabled={action.isPending} onClick={() => action.mutate(accountManager.startSignIn)}>
        Open the browser again
      </Button>
      <Button onClick={() => action.mutate(accountManager.cancelSignIn)} type="button">
        Cancel
      </Button>
    </>
  );
}

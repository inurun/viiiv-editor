import { describeProblem, useValue, type AccountManager } from "@viiiv/client";
import { useWords } from "@viiiv/i18n";

import { useAction, type Action } from "../action";
import { useHost } from "../host";
import { openAccountPage } from "../ipc";
import { Button } from "../ui/Button";
import { Confirm } from "../ui/Dialog";
import { TextField } from "../ui/Field";

// `isElsewhere` tells that the Host is on another PC, whose browser opens to sign in.
export function AccountSettings({ isElsewhere = false }: { isElsewhere?: boolean }) {
  const t = useWords();
  const host = useHost();
  const account = useValue(host.account);
  const { accountManager } = host;
  const action = useAction();

  if (!account) return null;
  const { isSigningIn, problem } = account;
  // What a person has just done says more than what happened before.
  const shown = action.error ?? (action.isPending ? null : problem);
  const { account: words } = t;

  return (
    <section aria-label={words.title}>
      <h2>{words.titleWithPlan(words.plans[account.plan])}</h2>
      {account.plan !== "none" ? (
        <>
          <p>{account.email}</p>
          <div className="inline">
            <Button
              disabled={action.isPending}
              onClick={() => action.mutate(accountManager.refresh)}
            >
              {words.refresh}
            </Button>
            <Button disabled={action.isPending} onClick={() => action.mutate(openAccountPage)}>
              {words.manage}
            </Button>
            <Confirm
              isBusy={action.isPending}
              label={words.signOut}
              note={words.signOutNote}
              run={() => action.mutate(accountManager.signOut)}
            />
          </div>
          <p className="note">{words.elsewhereNote}</p>
        </>
      ) : isSigningIn ? (
        <Waiting accountManager={accountManager} action={action} isElsewhere={isElsewhere} />
      ) : (
        <Button
          disabled={action.isPending}
          onClick={() => action.mutate(accountManager.startSignIn)}
        >
          {isElsewhere ? words.signInWithThatPc : words.signInWith}
        </Button>
      )}
      {shown !== null && <p role="alert">{describeProblem(t, shown)}</p>}
    </section>
  );
}

type WaitingProps = { action: Action; accountManager: AccountManager; isElsewhere: boolean };

function Waiting({ action, accountManager, isElsewhere }: WaitingProps) {
  const t = useWords();
  return (
    <>
      <p>{isElsewhere ? t.account.continueInThatPc : t.account.continueIn}</p>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          const url = String(new FormData(event.currentTarget).get("url"));
          action.mutate(() => accountManager.finishSignIn(url));
        }}
      >
        <p>{t.account.returnNote}</p>
        <TextField label={t.account.signInUrl} name="url" required />
        <Button disabled={action.isPending} type="submit">
          {t.account.signIn}
        </Button>
      </form>
      <Button disabled={action.isPending} onClick={() => action.mutate(accountManager.startSignIn)}>
        {t.account.openAgain}
      </Button>
      <Button onClick={() => action.mutate(accountManager.cancelSignIn)} type="button">
        {t.cancel}
      </Button>
    </>
  );
}

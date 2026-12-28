import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { describeProblem, PLANS, SIGN_OUT_NOTE, type SignIn } from "@viiiv/client";
import { useEffect } from "react";

import { accountManager, ipc } from "./ipc";

const ACCOUNT = ["account"];

const useAction = () => useMutation({ mutationFn: (run: () => Promise<void>) => run() });

type Action = ReturnType<typeof useAction>;

const inputOf = (form: HTMLFormElement, name: string) => String(new FormData(form).get(name));

export function AccountSettings() {
  const queries = useQueryClient();
  const { data: account } = useQuery({ queryKey: ACCOUNT, queryFn: ipc.account });
  const action = useAction();

  useEffect(() => {
    void ipc.watchAccount(() => void queries.invalidateQueries({ queryKey: ACCOUNT }));
  }, [queries]);

  if (!account) return null;
  const { signIn, problem } = account;
  // What a person has just done says more than what happened before.
  const shown = action.error ?? (action.isPending ? null : problem);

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
            onClick={() => action.mutate(accountManager.signOut)}
            title={SIGN_OUT_NOTE}
            type="button"
          >
            ログアウト
          </button>
        </>
      ) : signIn ? (
        <Waiting action={action} signIn={signIn} />
      ) : (
        <Start action={action} />
      )}
      {shown !== null && <p role="alert">{describeProblem(shown)}</p>}
    </details>
  );
}

function Start({ action }: { action: Action }) {
  return (
    <>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          const email = inputOf(event.currentTarget, "email");
          action.mutate(() => accountManager.startEmail(email));
        }}
      >
        <label>
          メールアドレス
          <input autoComplete="email" name="email" required type="email" />
        </label>
        <button disabled={action.isPending} type="submit">
          コードを送る
        </button>
      </form>
      <button
        disabled={action.isPending}
        onClick={() => action.mutate(accountManager.startGoogle)}
        type="button"
      >
        Google でログイン
      </button>
    </>
  );
}

function Waiting({ signIn, action }: { signIn: SignIn; action: Action }) {
  return (
    <>
      {signIn.type === "google" ? (
        <p>ブラウザでログインを続けてください。</p>
      ) : (
        <form
          onSubmit={(event) => {
            event.preventDefault();
            const code = inputOf(event.currentTarget, "code");
            action.mutate(() => accountManager.verifyEmail(code));
          }}
        >
          <p>{signIn.email} に 6 桁のコードを送りました。10 分以内に入力してください。</p>
          <label>
            コード
            <input autoComplete="one-time-code" inputMode="numeric" name="code" required />
          </label>
          <button disabled={action.isPending} type="submit">
            ログイン
          </button>
          <button
            disabled={action.isPending}
            onClick={() => action.mutate(() => accountManager.startEmail(signIn.email))}
            type="button"
          >
            もう一度送る
          </button>
        </form>
      )}
      <button onClick={() => action.mutate(accountManager.cancelSignIn)} type="button">
        やめる
      </button>
    </>
  );
}

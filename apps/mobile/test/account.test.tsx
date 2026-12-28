// @vitest-environment jsdom
import { createValue, SIGN_OUT_NOTE, type Account } from "@viiiv/client";
import { act } from "react";
import { createRoot } from "react-dom/client";
import { beforeAll, expect, test, vi } from "vitest";

import { AccountButton } from "../src/AccountView";
import { alerts } from "./react-native";

const SIGNED_OUT: Account = { plan: "none", signIn: null, problem: null };

const account = createValue<Account | null>(null);
const done = () => vi.fn<() => Promise<void>>(async () => {});
const accountManager = {
  startEmail: done(),
  verifyEmail: done(),
  startGoogle: done(),
  cancelSignIn: done(),
  refresh: done(),
  signOut: done(),
};

const container = document.body.appendChild(document.createElement("div"));
const root = createRoot(container);
const render = (isOnline: boolean) =>
  act(async () =>
    root.render(<AccountButton host={{ account, accountManager }} isOnline={isOnline} />),
  );
const button = (label: string) =>
  [...container.querySelectorAll("button")].find((found) => found.textContent === label)!;
const press = (label: string) => act(async () => button(label).click());
const tell = (next: Account) => act(async () => account.set(next));

async function type(label: string, value: string) {
  const field = container.querySelector<HTMLInputElement>(`[aria-label="${label}"]`)!;
  const { set } = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!;
  await act(async () => {
    set!.call(field, value);
    field.dispatchEvent(new Event("input", { bubbles: true }));
  });
}

beforeAll(async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  await render(true);
});

test("there is nothing to open until the PC tells about its account", async () => {
  expect(button("アカウント").disabled).toBe(true);
  await tell(SIGNED_OUT);
  await press("アカウント");
  expect(container.textContent).toContain("未ログイン");
});

test("a code from an email signs in the PC, and a wrong one is told in words", async () => {
  await type("メールアドレス", " person@example.com ");
  await press("コードを送る");
  expect(accountManager.startEmail).toHaveBeenCalledWith("person@example.com");
  await tell({ ...SIGNED_OUT, signIn: { type: "code", email: "person@example.com" } });
  accountManager.verifyEmail.mockImplementationOnce(() => Promise.reject("invalid_code"));
  await type("コード", "123456");
  await press("ログイン");
  expect(accountManager.verifyEmail).toHaveBeenCalledWith("123456");
  expect(container.textContent).toContain("コードが違うか、期限が切れています");
});

test("Google is asked on the PC and can be canceled", async () => {
  await tell(SIGNED_OUT);
  await press("PC のブラウザを開いて Google でログイン");
  expect(accountManager.startGoogle).toHaveBeenCalledTimes(1);
  await tell({ ...SIGNED_OUT, signIn: { type: "google" } });
  await press("やめる");
  expect(accountManager.cancelSignIn).toHaveBeenCalledTimes(1);
});

test("the plan is shown, and signing out warns first", async () => {
  await tell({ plan: "pro", email: "person@example.com", signIn: null, problem: null });
  expect(container.textContent).toContain("プラン：サブスク");
  await press("プランを更新");
  expect(accountManager.refresh).toHaveBeenCalledTimes(1);
  await press("ログアウト");
  expect(accountManager.signOut).not.toHaveBeenCalled();
  const shown = alerts.pop()!;
  expect(shown.note).toBe(SIGN_OUT_NOTE);
  await act(async () => shown.choices.find(({ text }) => text === "ログアウト")!.onPress?.());
  expect(accountManager.signOut).toHaveBeenCalledTimes(1);
});

test("an ended session and a lost connection are told", async () => {
  await tell({ ...SIGNED_OUT, problem: "session_ended" });
  await render(false);
  expect(container.textContent).toContain("もう一度ログインしてください");
  expect(container.textContent).toContain("PC に接続していません");
  expect(button("コードを送る").disabled).toBe(true);
});

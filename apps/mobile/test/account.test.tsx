// @vitest-environment jsdom
import { createValue, type Account } from "@viiiv/client";
import type { LinkState, RemoteHost } from "@viiiv/remote";
import { setLanguage, wordsOf } from "@viiiv/i18n";
import { act } from "react";
import { createRoot } from "react-dom/client";
import { beforeAll, expect, test, vi } from "vitest";

import { AccountButton } from "../src/AccountView";
import { connection } from "../src/connection";
import { browser } from "./expo";
import { alerts, links, Platform } from "./react-native";

const { account: t } = wordsOf("ja");
const SIGNED_OUT: Account = { plan: "none", isSigningIn: false, problem: null };
const PAGE = "https://auth.viiiv.inurun.work/api/auth/oauth2/authorize?state=a";
const BACK = "work.inurun.viiiv:/oauth/callback?code=b&state=a";

const account = createValue<Account | null>(null);
const done = () => vi.fn<() => Promise<void>>(async () => {});
const accountManager = {
  startSignIn: done(),
  startSignInOnDevice: vi.fn<() => Promise<string>>(async () => PAGE),
  finishSignIn: vi.fn<(url: string) => Promise<void>>(async () => {}),
  cancelSignIn: done(),
  refresh: done(),
  signOut: done(),
};

const state = createValue<LinkState>("online");
const host = { state, account, accountManager };

const container = document.body.appendChild(document.createElement("div"));
const root = createRoot(container);
const render = (isOnline: boolean) =>
  act(async () => root.render(<AccountButton host={host} isOnline={isOnline} />));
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
  setLanguage("ja");
  await render(true);
});

test("there is nothing to open until the PC tells about its account", async () => {
  expect(button("アカウント").disabled).toBe(true);
  await tell(SIGNED_OUT);
  await press("アカウント");
  expect(container.textContent).toContain(t.plans.none);
});

test("the browser of this device signs in the PC", async () => {
  browser.answer = { type: "success", url: BACK };
  await press(t.signInWith);
  expect(browser.opened).toEqual([PAGE]);
  expect(accountManager.finishSignIn).toHaveBeenCalledExactlyOnceWith(BACK);
  expect(accountManager.startSignIn).not.toHaveBeenCalled();
});

test("a page of another server is not opened", async () => {
  browser.opened = [];
  for (const page of [
    "https://auth.example/api/auth/oauth2/authorize?state=a",
    "https://auth.viiiv.inurun.work.example/api/auth/oauth2/authorize?state=a",
    "file:///etc/passwd",
  ]) {
    accountManager.startSignInOnDevice.mockResolvedValueOnce(page);
    // oxlint-disable-next-line no-await-in-loop
    await press(t.signInWith);
  }
  expect(browser.opened).toEqual([]);
  expect(accountManager.cancelSignIn).toHaveBeenCalledTimes(3);
  expect(container.textContent).toContain(t.problems.sign_in_failed);
});

test("what comes back waits for the connection and is sent again if it was lost", async () => {
  accountManager.finishSignIn.mockClear();
  accountManager.finishSignIn.mockImplementationOnce(async () => {
    state.set("connecting");
    throw "lost";
  });
  await press(t.signInWith);
  expect(accountManager.finishSignIn).toHaveBeenCalledTimes(1);
  await act(async () => state.set("online"));
  expect(accountManager.finishSignIn).toHaveBeenCalledTimes(2);
  expect(container.textContent).not.toContain("lost");
});

test("a sign-in whose answer was lost is not an error, but a second one is", async () => {
  accountManager.finishSignIn.mockClear();
  accountManager.finishSignIn
    .mockImplementationOnce(async () => {
      state.set("connecting");
      throw "lost";
    })
    .mockRejectedValueOnce("already_signed_in");
  await press(t.signInWith);
  await act(async () => state.set("online"));
  expect(accountManager.finishSignIn).toHaveBeenCalledTimes(2);
  expect(container.textContent).not.toContain(t.problems.already_signed_in);

  accountManager.finishSignIn.mockRejectedValueOnce("already_signed_in");
  await press(t.signInWith);
  expect(container.textContent).toContain(t.problems.already_signed_in);
});

test("on Android it comes back as a link", async () => {
  accountManager.finishSignIn.mockClear();
  connection.set(host as unknown as RemoteHost);
  Platform.OS = "android";
  await press(t.signInWith);
  Platform.OS = "ios";
  expect(browser.opened.at(-1)).toBe(PAGE);
  expect(accountManager.finishSignIn).not.toHaveBeenCalled();
  await act(async () => {
    links.arrive("exp://127.0.0.1:8081");
    links.arrive("work.inurun.viiiv:/other?code=b");
    links.arrive(BACK);
  });
  expect(accountManager.finishSignIn).toHaveBeenCalledExactlyOnceWith(BACK);
  connection.set(null);
});

test("a copied URL finishes the sign-in, and a wrong one is told in words", async () => {
  accountManager.cancelSignIn.mockClear();
  accountManager.finishSignIn.mockClear();
  await tell({ ...SIGNED_OUT, isSigningIn: true });
  accountManager.finishSignIn.mockImplementationOnce(() => Promise.reject("wrong_return"));
  await type(t.signInUrl, ` ${BACK} `);
  await press("ログイン");
  expect(accountManager.finishSignIn).toHaveBeenCalledWith(BACK);
  expect(container.textContent).toContain(t.problems.wrong_return);
  await press("キャンセル");
  expect(accountManager.cancelSignIn).toHaveBeenCalledTimes(1);
});

test("the plan is shown, and signing out warns first", async () => {
  await tell({ plan: "pro", email: "person@example.com", isSigningIn: false, problem: null });
  expect(container.textContent).toContain("プラン：Pro");
  await press(t.refresh);
  expect(accountManager.refresh).toHaveBeenCalledTimes(1);
  await press("アカウントの画面をブラウザで開く");
  expect(links.opened).toEqual(["https://auth.viiiv.inurun.work/account"]);
  await press("ログアウト");
  expect(accountManager.signOut).not.toHaveBeenCalled();
  const shown = alerts.pop()!;
  expect(shown.note).toBe(t.signOutNote);
  await act(async () => shown.choices.find(({ text }) => text === "ログアウト")!.onPress?.());
  expect(accountManager.signOut).toHaveBeenCalledTimes(1);
});

test("an ended session and a lost connection are told", async () => {
  await tell({ ...SIGNED_OUT, problem: "session_ended" });
  await render(false);
  expect(container.textContent).toContain(t.problems.session_ended);
  expect(container.textContent).toContain("PC に接続していません");
  expect(button(t.signInWith).disabled).toBe(true);
});

// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act } from "react";
import { createRoot } from "react-dom/client";
import { beforeAll, expect, test, vi } from "vitest";

// Loaded on the first request otherwise, which takes too long on a busy machine.
import "../src/devHost";
import { AccountSettings } from "../src/screens/AccountSettings";
import { RelaySettings } from "../src/screens/RemoteSettings";

const container = document.body.appendChild(document.createElement("div"));

const button = (label: string) =>
  [...document.querySelectorAll("button")].find((found) => found.textContent === label)!;
const press = (label: string) => act(async () => button(label).click());
const shows = (text: string) =>
  act(() => vi.waitFor(() => expect(container.textContent).toContain(text), 3_000));

async function submit(name: string, value: string) {
  const field = container.querySelector<HTMLInputElement>(`[name=${name}]`)!;
  field.value = value;
  await act(async () => field.form!.requestSubmit());
}

beforeAll(async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  await act(async () =>
    createRoot(container).render(
      <QueryClientProvider client={client}>
        <AccountSettings />
        <RelaySettings />
      </QueryClientProvider>,
    ),
  );
  await shows("アカウント（未ログイン）");
});

test("the browser signs in, and the official Relay follows the account", async () => {
  await press("公式 Relay を使う");
  await shows("Relay：ログインが必要です");
  await shows("アカウントにログインしてください");
  expect(container.textContent).not.toContain("unknown command");

  await press("ブラウザでログイン");
  await shows("ブラウザでログインを続けてください");
  await shows("アカウント（無料）");
  expect(container.textContent).toContain("person@example.com");
  await shows("Relay：接続済み");

  await press("プランを更新");
  await shows("アカウント（サブスク）");
  await press("ログアウト");
  await press("ログアウト（実行）");
  await shows("アカウント（未ログイン）");
  await shows("Relay：ログインが必要です");
});

test("a sign-in is canceled, and a copied URL finishes another one", async () => {
  await press("ブラウザでログイン");
  await shows("ブラウザでログインを続けてください");
  await press("やめる");
  await vi.waitFor(() => expect(button("ブラウザでログイン")).toBeDefined());

  await press("ブラウザでログイン");
  await shows("ほかの人に渡さないでください");
  await submit("url", "https://example.com/");
  await shows("この URL ではログインできません");
  await submit("url", "http://127.0.0.1:1/callback?code=a");
  await shows("アカウント（無料）");
  expect(container.textContent).not.toContain("この URL では");
});

test("the account itself is managed in the browser", async () => {
  const open = vi.fn<typeof globalThis.open>(() => null);
  vi.stubGlobal("open", open);
  await press("アカウントの画面を開く");
  await vi.waitFor(() =>
    expect(open).toHaveBeenCalledWith(
      "https://auth.viiiv.inurun.work/account",
      "_blank",
      "noopener",
    ),
  );
});

// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act } from "react";
import { createRoot } from "react-dom/client";
import { beforeAll, expect, test, vi } from "vitest";

// Loaded on the first request otherwise, which takes too long on a busy machine.
import "../src/devHost";
import { AccountSettings } from "../src/AccountSettings";
import { RemoteSettings } from "../src/RemoteSettings";

const container = document.body.appendChild(document.createElement("div"));

const button = (label: string) =>
  [...container.querySelectorAll("button")].find((found) => found.textContent === label)!;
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
        <RemoteSettings projects={[]} />
      </QueryClientProvider>,
    ),
  );
  await shows("アカウント（未ログイン）");
});

test("a code from an email signs in, and the official Relay follows the account", async () => {
  await press("公式 Relay を使う");
  await shows("Relay：ログインが必要です");
  await shows("アカウントにログインしてください");
  expect(container.textContent).not.toContain("unknown command");

  await submit("email", "person@example.com");
  await shows("person@example.com に 6 桁のコードを送りました");
  await submit("code", "000000");
  await shows("コードが違うか、期限が切れています");
  await submit("code", "123456");
  await shows("アカウント（無料）");
  expect(container.textContent).toContain("person@example.com");
  expect(container.textContent).not.toContain("コードが違う");
  await shows("Relay：接続済み");

  await press("プランを更新");
  await shows("アカウント（サブスク）");
  await press("ログアウト");
  await shows("アカウント（未ログイン）");
  await shows("Relay：ログインが必要です");
});

test("a sign-in with Google is canceled and repeated", async () => {
  await press("Google でログイン");
  await shows("ブラウザでログインを続けてください");
  await press("やめる");
  await shows("コードを送る");
  await press("Google でログイン");
  await shows("アカウント（無料）");
  expect(container.textContent).toContain("google@example.com");
});

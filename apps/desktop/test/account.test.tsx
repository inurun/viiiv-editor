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

// A dialog comes last, and its button says the same as the one that opened it.
const button = (label: string) =>
  [...document.querySelectorAll("button")].filter((found) => found.textContent === label).at(-1)!;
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
  await shows("Account (Signed out)");
});

test("the browser signs in, and the official Relay follows the account", async () => {
  await press("Use the official Relay");
  await shows("Relay: Sign in needed");
  await shows("The official Relay needs an account");
  expect(container.textContent).not.toContain("unknown command");

  await press("Sign in with the browser");
  await shows("Continue in the browser");
  await shows("Account (Free)");
  expect(container.textContent).toContain("person@example.com");
  await shows("Relay: Connected");

  await press("Refresh plan");
  await shows("Account (Pro)");
  await press("Sign out");
  await press("Sign out");
  await shows("Account (Signed out)");
  await shows("Relay: Sign in needed");
});

test("a sign-in is canceled, and a copied URL finishes another one", async () => {
  await press("Sign in with the browser");
  await shows("Continue in the browser");
  await press("Cancel");
  await vi.waitFor(() => expect(button("Sign in with the browser")).toBeDefined());

  await press("Sign in with the browser");
  await shows("give this URL to anyone else");
  await submit("url", "https://example.com/");
  await shows("This URL can’t sign you in");
  await submit("url", "http://127.0.0.1:1/callback?code=a");
  await shows("Account (Free)");
  expect(container.textContent).not.toContain("This URL");
});

test("the account itself is managed in the browser", async () => {
  const open = vi.fn<typeof globalThis.open>(() => null);
  vi.stubGlobal("open", open);
  await press("Manage account");
  await vi.waitFor(() =>
    expect(open).toHaveBeenCalledWith(
      "https://auth.viiiv.inurun.work/account",
      "_blank",
      "noopener",
    ),
  );
});

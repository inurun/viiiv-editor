// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act } from "react";
import { createRoot } from "react-dom/client";
import { beforeAll, expect, test, vi } from "vitest";

// Loaded on the first request otherwise, which takes too long on a busy machine.
import "../src/devHost";
import { RemoteSettings } from "../src/RemoteSettings";

const container = document.body.appendChild(document.createElement("div"));
const writeText = vi.fn(async () => {});

const button = (label: string) =>
  [...container.querySelectorAll("button")].find((found) => found.textContent === label);
const shows = (text: string) =>
  act(() => vi.waitFor(() => expect(container.textContent).toContain(text), 3_000));

const devices = () => container.querySelectorAll("li");

async function setRelay(relay: string) {
  container.querySelector<HTMLInputElement>("[name=relay]")!.value = relay;
  await act(async () => container.querySelector("form")!.requestSubmit());
}

beforeAll(async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  vi.stubGlobal("navigator", { clipboard: { writeText }, userAgent: "" });
  await act(async () =>
    createRoot(container).render(
      <QueryClientProvider
        client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}
      >
        <RemoteSettings />
      </QueryClientProvider>,
    ),
  );
  await shows("Relay：切");
});

test("a pairing code is offered only while the Relay is connected", async () => {
  expect(button("端末を Pairing する")!.disabled).toBe(true);
  await setRelay("https://relay.example");
  await shows("not of the form wss://");
  await setRelay("wss://relay.example");
  await shows("Relay：接続済み");

  await act(async () => button("端末を Pairing する")!.click());
  await shows("コードをコピー");
  expect(container.querySelector("svg path")!.getAttribute("d")!.length).toBeGreaterThan(1_000);
  await act(async () => button("コードをコピー")!.click());
  await shows("コピーしました");
  const { value } = container.querySelector<HTMLInputElement>("[aria-label='Pairing コード']")!;
  expect(value).toMatch(/^viiiv1:/);
  expect(writeText).toHaveBeenCalledWith(value);

  await act(async () => button("やめる")!.click());
  await shows("端末を Pairing する");
  expect(container.querySelector("svg")).toBeNull();
});

test("revoking removes only that device", async () => {
  expect(devices()).toHaveLength(2);
  await act(async () => devices()[0]!.querySelector("button")!.click());
  await vi.waitFor(() => expect(devices()).toHaveLength(1));
  expect(devices()[0]!.textContent).toContain("開発用の端末 2");
});

// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act } from "react";
import { createRoot } from "react-dom/client";
import { beforeAll, expect, test, vi } from "vitest";

// Loaded on the first request otherwise, which takes too long on a busy machine.
import "../src/devHost";
import { RemoteSettings } from "../src/RemoteSettings";

const PROJECTS = [
  { id: "default", name: "既定", path: null, scripts: ["default", "第1話"] },
  { id: "other", name: "別", path: null, scripts: ["第1話"] },
];

const container = document.body.appendChild(document.createElement("div"));
const writeText = vi.fn(async () => {});

const button = (label: string) =>
  [...container.querySelectorAll("button")].find((found) => found.textContent === label);
const shows = (text: string) =>
  act(() => vi.waitFor(() => expect(container.textContent).toContain(text), 3_000));

const devices = () => container.querySelectorAll("li");

async function choose(within: ParentNode, name: string, value: string) {
  const select = within.querySelector<HTMLSelectElement>(`[name=${name}]`)!;
  select.value = value;
  await act(async () => select.dispatchEvent(new Event("change", { bubbles: true })));
}
const check = (within: ParentNode, text: string) =>
  act(async () =>
    [...within.querySelectorAll("label")]
      .find((label) => label.textContent === text)!
      .querySelector("input")!
      .click(),
  );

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
        <RemoteSettings projects={PROJECTS} />
      </QueryClientProvider>,
    ),
  );
  await shows("Relay：切");
});

test("a pairing code is offered only while the Relay is connected", async () => {
  expect(button("招待コードを作る")!.disabled).toBe(true);
  await setRelay("https://relay.example");
  await shows("not of the form wss://");
  await setRelay("wss://relay.example");
  await shows("Relay：接続済み");

  await act(async () => button("招待コードを作る")!.click());
  await shows("コードをコピー");
  expect(container.querySelector("svg path")!.getAttribute("d")!.length).toBeGreaterThan(1_000);
  await act(async () => button("コードをコピー")!.click());
  await shows("コピーしました");
  const { value } = container.querySelector<HTMLInputElement>("[aria-label='Pairing コード']")!;
  expect(value).toMatch(/^viiiv1:/);
  expect(writeText).toHaveBeenCalledWith(value);

  await act(async () => button("やめる")!.click());
  await shows("招待コードを作る");
  expect(container.querySelector("svg")).toBeNull();
});

test("an invitation says what it shares, and shares nothing by accident", async () => {
  await choose(container, "role", "guest");
  await choose(container, "scope", "scripts");
  expect(button("招待コードを作る")!.disabled).toBe(true);
  await check(container, "別/第1話");
  await act(async () => button("招待コードを作る")!.click());
  await shows("ゲスト：別/第1話");
  await act(async () => button("やめる")!.click());
  await shows("招待コードを作る");
});

test("whoever gets less than everything is a guest unless the person says otherwise", async () => {
  const role = () => container.querySelector<HTMLSelectElement>("[name=role]")!.value;
  expect(role()).toBe("owner");
  expect(container.textContent).toContain("共有する範囲の外にも手が届きます");
  expect(container.textContent).toContain("と Project の作成");
  await choose(container, "scope", "projects");
  expect(role()).toBe("guest");
  expect(container.textContent).toContain("Script の作成・編集と、Plugin の操作・再生だけ");
  await choose(container, "scope", "scripts");
  expect(role()).toBe("guest");
  expect(container.textContent).not.toContain("Script の作成");
  await choose(container, "role", "owner");
  expect(container.textContent).not.toContain("Project の作成");
  await choose(container, "scope", "projects");
  expect(role()).toBe("owner");
});

test("the role and the scope of a device can be changed", async () => {
  expect(devices()[0]!.textContent).toContain("ゲスト：既定");
  const edit = [...devices()[0]!.querySelectorAll("button")].find(
    (found) => found.textContent === "権限",
  )!;
  await act(async () => edit.click());
  await choose(devices()[0]!, "role", "owner");
  await check(devices()[0]!, "別");
  await act(async () => devices()[0]!.querySelector("form")!.requestSubmit());
  await shows("所有者：既定、別");
  expect(devices()[1]!.textContent).toContain("所有者：すべての Project");
});

test("revoking removes only that device", async () => {
  expect(devices()).toHaveLength(2);
  await act(async () => [...devices()[0]!.querySelectorAll("button")].at(-1)!.click());
  await vi.waitFor(() => expect(devices()).toHaveLength(1));
  expect(devices()[0]!.textContent).toContain("開発用の端末 2");
});

// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act } from "react";
import { createRoot } from "react-dom/client";
import { beforeAll, expect, test, vi } from "vitest";

// Loaded on the first request otherwise, which takes too long on a busy machine.
import "../src/devHost";
import { DeviceSettings, RelaySettings, Share } from "../src/screens/RemoteSettings";

const PROJECTS = [
  { id: "default", name: "既定", path: null, scripts: ["default", "第1話"] },
  { id: "other", name: "別", path: null, scripts: ["第1話"] },
];

const container = document.body.appendChild(document.createElement("div"));
const writeText = vi.fn(async () => {});

// A dialog is outside of the container.
const button = (label: string, within: ParentNode = document) =>
  [...within.querySelectorAll("button")].find((found) => found.textContent === label);
const dialog = () => document.querySelector("[role=dialog], [role=alertdialog]")!;
const shows = (text: string) =>
  act(() => vi.waitFor(() => expect(container.textContent).toContain(text), 3_000));

const devices = () => container.querySelectorAll('[aria-label="Devices"] > li');
const role = () => (button("Owner")!.ariaPressed === "true" ? "owner" : "guest");

const press = (label: string, within?: ParentNode) =>
  act(async () => button(label, within)!.click());
const check = (within: ParentNode, text: string) =>
  act(async () =>
    [...within.querySelectorAll("label")]
      .find((label) => label.textContent === text)!
      .querySelector("input")!
      .click(),
  );

async function share(scope: string) {
  const select = container.querySelector<HTMLElement>('[role=combobox][aria-label="Access"]')!;
  await act(async () => select.click());
  const option = [...document.querySelectorAll<HTMLElement>("[role=option]")].find(
    (found) => found.textContent === scope,
  )!;
  await act(async () => option.click());
}

async function setRelay(relay: string) {
  const input = container.querySelector<HTMLInputElement>("[name=relay]")!;
  input.value = relay;
  await act(async () => input.form!.requestSubmit());
}

beforeAll(async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  vi.stubGlobal("navigator", { clipboard: { writeText }, userAgent: "" });
  await act(async () =>
    createRoot(container).render(
      <QueryClientProvider
        client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}
      >
        <Share openRelay={() => {}} projects={PROJECTS} />
        <DeviceSettings openRelay={() => {}} projects={PROJECTS} />
        <RelaySettings />
      </QueryClientProvider>,
    ),
  );
  await shows("Relay: Off");
});

test("a pairing code is offered only while the Relay is connected", async () => {
  expect(button("Create code")!.disabled).toBe(true);
  await setRelay("https://relay.example");
  await shows("not of the form wss://");
  await setRelay("wss://relay.example");
  await shows("Relay: Connected");

  await act(async () => button("Create code")!.click());
  await shows("Copy");
  expect(container.querySelector(".qr path")!.getAttribute("d")!.length).toBeGreaterThan(1_000);
  await act(async () => button("Copy")!.click());
  await shows("Copied");
  expect(container.querySelector("[role=timer]")!.textContent).toMatch(/^1 device · \d+:\d\d$/);
  const { value } = container.querySelector<HTMLInputElement>("input[readonly]")!;
  expect(value).toMatch(/^viiiv1:/);
  expect(writeText).toHaveBeenCalledWith(value);

  await act(async () => button("Cancel")!.click());
  await shows("Create code");
  expect(container.querySelector(".qr")).toBeNull();
});

test("an invitation says what it shares, and shares nothing by accident", async () => {
  await press("Guest");
  await share("Selected Scripts");
  expect(button("Create code")!.disabled).toBe(true);
  await check(container, "別/第1話");
  await act(async () => button("Create code")!.click());
  await shows("Guest · 別/第1話");
  await act(async () => button("Cancel")!.click());
  await shows("Create code");
});

test("whoever gets less than everything is a guest unless the person says otherwise", async () => {
  expect(role()).toBe("owner");
  expect(container.textContent).toContain("reach beyond what you share");
  expect(container.textContent).toContain("create Projects");
  await share("Selected Projects");
  expect(role()).toBe("guest");
  expect(container.textContent).toContain("Create, edit and play Scripts");
  await share("Selected Scripts");
  expect(role()).toBe("guest");
  expect(container.textContent).not.toContain("Create, edit");
  await press("Owner");
  expect(container.textContent).not.toContain("create Projects");
  await share("Selected Projects");
  expect(role()).toBe("owner");
});

test("the role and the scope of a device can be changed", async () => {
  expect(devices()[0]!.textContent).toContain("Guest · 既定");
  await press("Access", devices()[0]);
  await press("Owner", dialog());
  await check(dialog(), "別");
  await press("Save", dialog());
  await shows("Owner · 既定, 別");
  expect(devices()[1]!.textContent).toContain("Owner · All Projects");
});

test("revoking removes only that device", async () => {
  expect(devices()).toHaveLength(2);
  await act(async () => devices()[0]!.querySelector<HTMLElement>('[aria-label="Remove"]')!.click());
  expect(dialog().textContent).toContain("without a new code");
  await press("Remove", dialog());
  await vi.waitFor(() => expect(devices()).toHaveLength(1));
  expect(devices()[0]!.textContent).toContain("Test device 2");
});

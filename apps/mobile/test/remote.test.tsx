// @vitest-environment jsdom
import { createValue, type Account, type Store, type Workspace } from "@viiiv/client";
import type { Access, RemoteHost } from "@viiiv/remote";
import { act } from "react";
import { createRoot } from "react-dom/client";
import { beforeAll, expect, test, vi } from "vitest";

import { createMock } from "../src/mock";
import { Remote } from "../src/Remote";

const container = document.body.appendChild(document.createElement("div"));
const button = (label: string) =>
  [...container.querySelectorAll("button")].find((found) => found.textContent === label);
const press = (label: string) => act(async () => button(label)!.click());

const access = (role: Access["role"], canCreateScripts: boolean): Access => ({
  role,
  canCreateProjects: role === "owner",
  projects: [{ id: "a", name: "作品", canCreateScripts, scripts: ["第1話", "第2話"] }],
});

const host = {
  state: createValue("online"),
  access: createValue<Access | null>(null),
  workspace: createValue<Workspace | null>(null),
  notice: createValue(""),
  store: createValue<Store | null>(null),
  account: createValue<Account | null>(null),
  open: vi.fn(),
  createScript: vi.fn(async () => {}),
  createProject: vi.fn(async () => {}),
};

beforeAll(async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  const root = createRoot(container);
  await act(async () => root.render(<Remote host={host as unknown as RemoteHost} />));
});

test("a guest chooses among the shared Scripts and gets nothing to manage or make", async () => {
  await act(async () => host.access.set(access("guest", false)));
  expect(container.textContent).toContain("Guest");
  expect(container.textContent).not.toContain("アカウント");
  expect(container.textContent).not.toContain("Plugin");
  await press("Script を選ぶ ▾");
  expect(container.querySelector("[aria-label$=の名前]")).toBeNull();
  await press("第2話");
  expect(host.open).toHaveBeenCalledWith({ projectId: "a", scriptId: "第2話" });
  expect(button("第2話")).toBeUndefined();
});

test("a device that may make a Script names it", async () => {
  await act(async () => host.access.set(access("guest", true)));
  await press("Script を選ぶ ▾");
  expect(container.querySelector("[aria-label='新しい Project の名前']")).toBeNull();
  const field = container.querySelector<HTMLInputElement>("[aria-label='新しい Script の名前']")!;
  const setValue = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!;
  await act(async () => {
    setValue.call(field, " 第3話 ");
    field.dispatchEvent(new Event("input", { bubbles: true }));
  });
  await press("作る");
  expect(host.createScript).toHaveBeenCalledWith("a", "第3話");
});

test("others at the Script are shown with their rows, and why it was closed", async () => {
  const mock = createMock();
  await act(async () => host.workspace.set(mock));
  await act(async () => mock.people.load([{ id: 1, name: "別の人", role: "owner", row: 2 }]));
  expect(container.textContent).toContain("別の人（Owner）");
  const rows = [...container.querySelectorAll("[data-row]")];
  expect(rows.filter((row) => row.textContent!.includes("別の人"))).toHaveLength(1);
  await act(async () => {
    host.workspace.set(null);
    host.notice.set("第1話 を閉じました");
  });
  expect(container.textContent).toContain("第1話 を閉じました");
  expect(container.textContent).toContain("Script を選んでください。");
});

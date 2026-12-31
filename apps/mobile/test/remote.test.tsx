// @vitest-environment jsdom
import { createValue, type Account, type Store, type Surface, type Workspace } from "@viiiv/client";
import type { Access, RemoteHost } from "@viiiv/remote";
import { setLanguage, type Text } from "@viiiv/i18n";
import { act } from "react";
import { createRoot } from "react-dom/client";
import { beforeAll, expect, test, vi } from "vitest";

import { createMock } from "../src/mock";
import { Remote } from "../src/Remote";
import { device, getItem } from "./expo";
import { comeBack, moveKeyboard } from "./react-native";

const container = document.body.appendChild(document.createElement("div"));
const button = (label: string) =>
  [...container.querySelectorAll("button")].find((found) => found.textContent === label);
const press = (label: string) => act(async () => button(label)!.click());

const access = (role: Access["role"], canCreateScripts: boolean): Access => ({
  role,
  canCreateProjects: role === "owner",
  projects: [
    {
      id: "a",
      name: "作品",
      canCreateScripts,
      canOrganize: role === "owner",
      isMissing: false,
      scripts: ["第1話", "第2話"],
    },
  ],
});

const host = {
  state: createValue("online"),
  access: createValue<Access | null>(null),
  workspace: createValue<Workspace | null>(null),
  notice: createValue<Text>(""),
  store: createValue<Store | null>(null),
  account: createValue<Account | null>(null),
  open: vi.fn(),
  createScript: vi.fn(async () => {}),
  createProject: vi.fn(async () => {}),
};

beforeAll(async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  setLanguage("ja");
  const root = createRoot(container);
  await act(async () => root.render(<Remote host={host as unknown as RemoteHost} />));
});

test("a guest chooses among the shared Scripts and gets nothing to manage or make", async () => {
  await act(async () => host.access.set(access("guest", false)));
  expect(container.textContent).toContain("ゲスト");
  expect(container.textContent).not.toContain("アカウント");
  expect(container.textContent).not.toContain("プラグイン");
  await press("台本を選択 ▾");
  expect(container.querySelector("[aria-label$=の名前]")).toBeNull();
  await press("第2話");
  expect(host.open).toHaveBeenCalledWith({ projectId: "a", scriptId: "第2話" });
  expect(button("第2話")).toBeUndefined();
});

test("a device that may make a Script names it", async () => {
  await act(async () => host.access.set(access("guest", true)));
  await press("台本を選択 ▾");
  expect(container.querySelector("[aria-label='新しいプロジェクトの名前']")).toBeNull();
  const field = container.querySelector<HTMLInputElement>("[aria-label='新しい台本の名前']")!;
  const setValue = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!;
  await act(async () => {
    setValue.call(field, " 第3話 ");
    field.dispatchEvent(new Event("input", { bubbles: true }));
  });
  await press("作成");
  expect(host.createScript).toHaveBeenCalledWith("a", "第3話");
});

test("others at the Script are shown with their rows, and why it was closed", async () => {
  const mock = createMock();
  await act(async () => host.workspace.set(mock));
  await act(async () => mock.people.load([{ id: 1, name: "別の人", role: "owner", row: 2 }]));
  expect(container.textContent).toContain("別の人（所有者）");
  const rows = [...container.querySelectorAll("[data-row]")];
  expect(rows.filter((row) => row.textContent!.includes("別の人"))).toHaveLength(1);
  await act(async () => {
    host.workspace.set(null);
    host.notice.set("第1話 を閉じました");
  });
  expect(container.textContent).toContain("第1話 を閉じました");
  expect(container.textContent).toContain("台本を選択");
});

test("each device reads what the Host says in its own language", async () => {
  const notice = { en: "Episode 1 was closed", ja: "第1話 が閉じられました" };
  await act(async () => host.notice.set(notice));
  expect(container.textContent).toContain(notice.ja);
  await press("言語");
  await press("English");
  expect(container.textContent).toContain(notice.en);
  expect(container.textContent).not.toContain(notice.ja);
  expect(container.textContent).toContain("Connected (Guest)");
  expect(getItem("language")).toBe("en");
});

test("the language of the system counts unless a person has chosen one", async () => {
  await press("System");
  expect(container.textContent).toContain("接続済み（ゲスト）");
  await act(async () => {
    device.languages = ["fr-FR"];
    comeBack();
  });
  expect(container.textContent).toContain("Connected (Guest)");
});

test("a lost connection is told, and the Script stays but cannot be changed", async () => {
  await act(async () => {
    setLanguage("ja");
    host.workspace.set(createMock());
    host.state.set("connecting");
  });
  expect(container.textContent).toContain("再接続しています");
  expect(container.querySelectorAll("[data-row]").length).toBeGreaterThan(0);
  expect(container.querySelector<HTMLInputElement>("[aria-label='台詞']")!.readOnly).toBe(true);
  expect(button("行を追加")!.disabled).toBe(true);
  await act(async () => host.state.set("refused"));
  expect(container.textContent).not.toContain("再接続しています");
  expect(button("もう一度ペアリング")).toBeDefined();
  await act(async () => host.state.set("online"));
  expect(button("もう一度ペアリング")).toBeUndefined();
});

const shown = (surfaces: Surface[]) =>
  ({ plugins: [{ id: "it", name: "It", isEnabled: true, surfaces, access: [] }] }) as never;

test("a plugin gets a tab for each of its surfaces about the Script", async () => {
  await act(async () => host.store.set(shown(["timeline-track", "modal", "line-row"])));
  await press("パネル");
  expect(button("トラック")).toBeDefined();
  expect(button("ダイアログ")).toBeDefined();
  expect(button("行の目印")).toBeUndefined();
  expect(button("台本の設定")).toBeUndefined();
  await act(async () => host.store.set(null));
  expect(button("モード")).toBeDefined();
  expect(button("台本の設定")).toBeUndefined();
});

const newScript = () => container.querySelector("[aria-label='新しい台本の名前']");

test("a sheet stays open while a person types in it, and the buttons behind it make room", async () => {
  await act(async () => {
    host.access.set(access("guest", true));
    host.workspace.set(createMock());
  });
  await press(" / mock ▾");
  expect(newScript()).not.toBeNull();
  const field = newScript();
  await act(async () => moveKeyboard("keyboardDidShow"));
  expect(newScript()).toBe(field);
  expect(button("ペアリングを解除")).toBeUndefined();
  await act(async () => moveKeyboard("keyboardDidHide"));
  expect(newScript()).toBe(field);
  expect(button("ペアリングを解除")).toBeDefined();
});

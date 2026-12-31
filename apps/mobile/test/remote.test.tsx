// @vitest-environment jsdom
import {
  createValue,
  nameOnly,
  type Account,
  type Assets,
  type Store,
  type Surface,
  type Workspace,
} from "@viiiv/client";
import type { Access, RemoteHost } from "@viiiv/remote";
import { everywhere, setLanguage, type Text } from "@viiiv/i18n";
import { act } from "react";
import { createRoot } from "react-dom/client";
import { beforeAll, expect, test, vi } from "vitest";

import { createMock } from "../src/mock";
import { Remote } from "../src/Remote";
import { device, files, getItem, players } from "./expo";
import { alerts, comeBack, moveKeyboard } from "./react-native";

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
  describeScripts: vi.fn(async (_: string, query: string) => [
    {
      ...nameOnly("第1話"),
      preview: "はじまり",
      lines: 12,
      lengthMs: 65_000,
      speakers: ["アリス"],
      found: query === "" ? null : "はじまりの朝",
    },
    nameOnly("第2話"),
  ]),
  renameScript: vi.fn<RemoteHost["renameScript"]>(async () => {}),
  deleteScript: vi.fn<RemoteHost["deleteScript"]>(async () => null),
  renameProject: vi.fn<RemoteHost["renameProject"]>(async () => null),
  assets: vi.fn(async (): Promise<Assets> => ({
    files: [
      { path: "assets/Rain.wav", media: "audio", bytes: 2_000, editedMs: null },
      { path: "assets/Face.png", media: "image", bytes: 3_000, editedMs: null },
      { path: "assets/Long.wav", media: "audio", bytes: 90_000_000, editedMs: null },
      { path: "assets/Film.mp4", media: "video", bytes: 4_000, editedMs: null },
    ],
    isCut: false,
  })),
  asset: vi.fn<RemoteHost["asset"]>(async () => new Uint8Array([7])),
};

const labelled = (label: string) =>
  container.querySelector<HTMLButtonElement>(`[aria-label="${label}"]`)!;
const starting = (text: string) =>
  [...container.querySelectorAll("button")].find((it) => it.textContent!.startsWith(text))!;
const type = (label: string, text: string) =>
  act(async () => {
    const field = labelled(label) as unknown as HTMLInputElement;
    const { set } = Object.getOwnPropertyDescriptor(Object.getPrototypeOf(field), "value")!;
    set!.call(field, text);
    field.dispatchEvent(new Event("input", { bubbles: true }));
  });
// What is typed is looked for after a moment.
const settle = () => act(() => new Promise((resolve) => setTimeout(resolve, 300)));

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
  expect(labelled("「第1話」のその他の操作")).toBeNull();
  expect(button("素材")).toBeUndefined();
  await act(async () => starting("第2話").click());
  expect(host.open).toHaveBeenCalledWith({ projectId: "a", scriptId: "第2話" });
  expect(starting("第2話")).toBeUndefined();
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
  await press("設定");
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
  await press("閉じる");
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
  await act(async () =>
    host.store.set(shown(["mode-view", "modal", "line-row", "timeline-track"])),
  );
  await press("パネル");
  expect(button("モード")).toBeDefined();
  expect(button("ダイアログ")).toBeDefined();
  // They have places of their own.
  expect(button("行の目印")).toBeUndefined();
  expect(button("トラック")).toBeUndefined();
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
  expect(button("設定")).toBeUndefined();
  await act(async () => moveKeyboard("keyboardDidHide"));
  expect(newScript()).toBe(field);
  expect(button("設定")).toBeDefined();
});

test("an owner finds, renames and deletes a Script after seeing what it is about", async () => {
  await press("閉じる");
  await act(async () => {
    setLanguage("ja");
    host.workspace.set(null);
    host.access.set(access("owner", true));
  });
  await press("台本を選択 ▾");
  await settle();
  expect(starting("第1話").textContent).toContain("はじまり");
  expect(starting("第1話").textContent).toContain("12 行 · 1:05 · アリス");
  expect(starting("第2話")).toBeDefined();
  await type("台本を検索", "朝");
  await settle();
  expect(host.describeScripts).toHaveBeenLastCalledWith("a", "朝");
  expect(starting("第1話").textContent).toContain("はじまりの朝");
  expect(starting("第2話")).toBeUndefined();

  await act(async () => labelled("「第1話」のその他の操作").click());
  await type("名前", "序章");
  await act(async () =>
    [...container.querySelectorAll("button")]
      .find((it) => it.textContent === "名前を変更")!
      .click(),
  );
  const key = { projectId: "a", scriptId: "第1話" };
  expect(host.renameScript).toHaveBeenCalledWith(key, "序章");
  await press("削除…");
  expect(host.deleteScript).not.toHaveBeenCalled();
  const { title, choices } = alerts.at(-1)!;
  expect(title).toBe("「第1話」を削除しますか？");
  host.deleteScript.mockRejectedValueOnce(everywhere((t) => t.remote.notConnected));
  await act(async () => choices.at(-1)!.onPress!());
  expect(host.deleteScript).toHaveBeenCalledWith(key);
  expect(container.textContent).toContain("PC に接続していません");
});

test("the names stay when the Host cannot tell more", async () => {
  await type("台本を検索", "");
  host.describeScripts.mockRejectedValue(everywhere((t) => t.remote.connectionLost));
  await act(async () =>
    host.access.set({
      ...access("owner", true),
      projects: [{ ...access("owner", true).projects[0]!, scripts: ["第1話", "第9話"] }],
    }),
  );
  await settle();
  expect(container.textContent).toContain("接続が切れました");
  expect(starting("第1話")).toBeDefined();
});

test("the files of a Project are heard and seen, unless they are too large", async () => {
  await press("素材");
  await settle();
  expect(labelled("「Rain.wav」を再生").textContent).toContain("assets/ · 2.0 KB");
  await act(async () => labelled("「Rain.wav」を再生").click());
  await settle();
  expect(host.asset).toHaveBeenLastCalledWith("a", "assets/Rain.wav", undefined);
  expect([...files.values()]).toEqual([new Uint8Array([7])]);
  await act(async () =>
    players.at(-1)!.report({ playing: true, didJustFinish: true, error: null }),
  );
  expect(files.size).toBe(0);

  host.asset.mockClear();
  await act(async () => labelled("「Long.wav」を再生").click());
  expect(host.asset).not.toHaveBeenCalled();
  expect(container.textContent).toContain("大きいため、ここでは開けません");
  await act(async () => labelled("「Film.mp4」を表示").click());
  expect(container.textContent).toContain("動画はここでは再生できません");

  await act(async () => labelled("「Face.png」を表示").click());
  await settle();
  expect(container.querySelector("img")!.src).toContain("asset-");
  const isAborted = () => host.asset.mock.lastCall![2]!.aborted;
  expect(isAborted()).toBe(false);
  await act(async () =>
    [...container.querySelectorAll("button")]
      .findLast((it) => it.textContent === "閉じる")!
      .click(),
  );
  expect(container.querySelector("img")).toBeNull();
  expect(isAborted()).toBe(true);
  await type("素材を検索", "film");
  expect(labelled("「Rain.wav」を再生")).toBeNull();
});

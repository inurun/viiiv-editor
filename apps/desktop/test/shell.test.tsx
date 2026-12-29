// @vitest-environment jsdom
import { SURFACES, type Surface } from "@viiiv/client";
import { act } from "react";
import { createRoot } from "react-dom/client";
import { beforeAll, expect, test, vi } from "vitest";

import { App } from "../src/App";
// Loaded on the first request otherwise, which takes too long on a busy machine.
import "../src/devHost";

const container = document.body.appendChild(document.createElement("div"));
const setValue = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!;

const shows = (text: string) =>
  act(() => vi.waitFor(() => expect(document.body.textContent).toContain(text), 3_000));
const find = (role: string, label: string, within: ParentNode = document) =>
  [...within.querySelectorAll<HTMLElement>(role)].find(
    (found) => found.textContent === label || found.ariaLabel === label,
  );

async function press(label: string, within?: ParentNode, role = "button") {
  const found = find(role, label, within);
  if (!found) throw new Error(`no ${role} ${label}`);
  await act(async () => {
    found.click();
    await new Promise((resolve) => setTimeout(resolve, 20));
  });
}
const type = (input: HTMLInputElement, value: string) =>
  act(async () => {
    setValue.call(input, value);
    input.dispatchEvent(new Event("input", { bubbles: true }));
  });
const enter = (input: HTMLInputElement) =>
  act(async () => {
    input.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    await new Promise((resolve) => setTimeout(resolve, 20));
  });
const dialog = () => document.querySelector<HTMLElement>("[role=dialog]")!;
const close = () => press("閉じる", dialog());
const field = (label: string) =>
  document.querySelector<HTMLInputElement>(`input[aria-label="${label}"]`)!;
const rows = () => container.querySelector<HTMLElement>(".rows")!;
const hasRows = (count: number) =>
  act(() => vi.waitFor(() => expect(rows()?.ariaLabel).toBe(`台本（${count} 行）`), 3_000));
const lines = () =>
  [...container.querySelectorAll<HTMLInputElement>("[data-row] > input")].map(({ value }) => value);

beforeAll(async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  HTMLCanvasElement.prototype.getContext = () => null;
  await act(async () => createRoot(container).render(<App />));
  await hasRows(4);
});

test("a plugin shows something at every one of the 13 surfaces", async () => {
  await press("既定の Project");
  await press("Store");
  await shows("全領域の例");
  await press("入れる", find("article", "com.example.everywhere"));
  const seen = new Set<Surface>();
  async function sees(surface: Surface) {
    await shows(`例：${SURFACES[surface]}`);
    seen.add(surface);
  }

  // Only one letter of a name fits where the speakers are.
  async function seesShort(surface: Surface, place: string) {
    const name = `${place} [aria-label="例：${SURFACES[surface]}"]`;
    await act(() => vi.waitFor(() => expect(document.querySelector(name)).not.toBeNull()));
    seen.add(surface);
  }

  await press("Plugins2");
  await shows("全領域の例");
  const row = find("li", "com.example.everywhere")!;
  await act(async () => row.querySelector<HTMLElement>("button")!.click());
  await sees("plugin-page");

  await press("Scripts");
  await press("default");
  await seesShort("line-row", ".avatar");
  await act(async () => field("row 3").focus());
  await seesShort("line-form", ".speakers");
  await sees("inspector");
  await press("提案 1");
  await sees("line-popover");
  await press("細かい調整");
  await sees("drawer");
  await close();
  await sees("bottom-panel");
  await sees("timeline-track");
  await press("台本の設定");
  await sees("speaker-picker");
  await press("全領域の例", dialog(), "[role=tab]");
  await sees("settings-page");
  await press("確認と選択", dialog(), "[role=tab]");
  await sees("modal");
  await close();
  await press("Export");
  await press("全領域の例全領域の例の説明");
  await sees("export-target");
  await press("全領域の例");
  await sees("mode-view");
  await press("Script");
  expect(seen).toEqual(new Set(Object.keys(SURFACES)));
});

test("a new Script is named, set up and then written", async () => {
  await press("新しい Script");
  await press("テンプレートから", document, "[role=menuitem]");
  await type(dialog().querySelector("input")!, "第1話");
  await press("作る", dialog());
  await shows("テンプレートはまだありません");
  await press("話者", dialog(), "[role=tab]");
  await press("話者を追加", dialog());
  expect(dialog().querySelectorAll("input")).toHaveLength(5);
  await press("書き始める", dialog());
  expect(lines()).toEqual([]);

  for (const text of ["一", "二"]) {
    await type(field("次の行"), text);
    await enter(field("次の行"));
  }
  await press("区切り");
  await type(field("次の行"), "おわり");
  await enter(field("次の行"));
  expect(lines()).toEqual(["一", "二", "おわり"]);
  expect(container.querySelectorAll(".entry.section")).toHaveLength(1);
});

async function paste(text = "三\n\n 四 \r\n") {
  const event = new Event("paste", { bubbles: true, cancelable: true });
  Object.assign(event, { clipboardData: { getData: () => text } });
  await act(async () => field("次の行").dispatchEvent(event));
}

test("several lines are pasted only after a look, and undone together", async () => {
  const before = lines();
  await paste();
  await press("やめる", dialog());
  expect(lines()).toEqual(before);
  await paste();
  await press("2 行を追加", dialog());
  expect(lines()).toEqual([...before, "三", "四"]);
  await press("元に戻す");
  expect(lines()).toEqual(before);
});

const next = () => field("次の行");
const above = () => next().closest(".entry")!.previousElementSibling?.querySelector("input")?.value;
const inputs = () => [...container.querySelectorAll<HTMLInputElement>("[data-row] > input")];
const write = async (text: string) => {
  await type(next(), text);
  await enter(next());
};
const marked = () => find("[role=toolbar]", "選んだ行の操作");
const wait = () => act(() => new Promise((resolve) => setTimeout(resolve, 60)));

test("the form for the next line stays when the line above it is undone or deleted", async () => {
  expect(lines()).toEqual(["一", "二", "おわり"]);
  await enter(inputs()[0]!);
  await wait();
  await write("間");
  await write("間の次");
  expect(lines()).toEqual(["一", "間", "間の次", "二", "おわり"]);
  expect(above()).toBe("間の次");
  await press("元に戻す");
  expect(above()).toBe("間");
  await press("元に戻す");
  expect(above()).toBe("一");
  await write("また間");
  expect(lines()).toEqual(["一", "また間", "二", "おわり"]);

  await press("元に戻す");
  await press("row 1 を選ぶ");
  await press("削除");
  expect(lines()).toEqual(["二", "おわり"]);
  expect(above()).toBe("おわり");
  await press("元に戻す");
});

test("a Script without any line can still be written", async () => {
  await enter(inputs()[1]!);
  await wait();
  for (const row of inputs()) await press(`${row.ariaLabel} を選ぶ`);
  await press("削除");
  expect(lines()).toEqual([]);
  expect(marked()).toBeUndefined();
  await write("最初から");
  expect(lines()).toEqual(["最初から"]);
  await press("元に戻す");
  await press("元に戻す");
  expect(lines()).toEqual(["一", "二", "おわり"]);
});

test("marked rows that are gone are not marked anymore", async () => {
  await write("消える行");
  const [first, last] = [inputs()[0]!, inputs().at(-1)!];
  await press(`${first.ariaLabel} を選ぶ`);
  await press(`${last.ariaLabel} を選ぶ`);
  expect(marked()!.textContent).toContain("2 行");
  await press("元に戻す");
  expect(marked()!.textContent).toContain("1 行");
  await press("選択を解除");
});

test("replacing needs matches of what is typed now", async () => {
  const before = lines();
  await press("検索と置換");
  await press("置換");
  const bar = document.querySelector<HTMLFormElement>(".find-bar")!;
  const replace = () =>
    [...bar.querySelectorAll("button")].find(({ textContent }) => textContent === "置換")!;
  const search = () =>
    act(async () => {
      bar.requestSubmit();
      await new Promise((resolve) => setTimeout(resolve, 20));
    });
  await type(field("検索"), "一");
  await type(field("置き換える文字"), "壱");
  expect(replace().disabled).toBe(true);
  await search();
  expect(replace().disabled).toBe(false);
  for (const query of ["", "二"]) {
    await type(field("検索"), query);
    expect(replace().disabled).toBe(true);
    await act(async () => replace().click());
    expect(lines()).toEqual(before);
  }
  await type(field("検索"), "一");
  await act(async () => {
    replace().click();
    await new Promise((resolve) => setTimeout(resolve, 40));
  });
  expect(lines()).toEqual(["壱", ...before.slice(1)]);

  const escape = (isComposing: boolean) =>
    act(async () =>
      field("検索").dispatchEvent(
        new KeyboardEvent("keydown", { key: "Escape", bubbles: true, isComposing }),
      ),
    );
  await escape(true);
  expect(document.querySelector(".find-bar")).not.toBeNull();
  await escape(false);
  expect(document.querySelector(".find-bar")).toBeNull();
});

test("the Script stays where it was after a look at another screen", async () => {
  await press("demo-50000");
  await hasRows(50_000);
  await act(async () => {
    rows().scrollTop = 40_000 * 50;
    rows().dispatchEvent(new Event("scroll", { bubbles: true }));
    await new Promise((resolve) => setTimeout(resolve, 50));
  });
  expect(field("row 40001")).not.toBeNull();
  await press("Export");
  await press("Script");
  expect(rows().scrollTop).toBe(40_000 * 50);
  expect(field("row 40001")).not.toBeNull();
});

test("the form follows many pasted lines out of the loaded rows, and back when they are undone", async () => {
  const scroll = () =>
    act(async () => {
      rows().dispatchEvent(new Event("scroll", { bubbles: true }));
      await new Promise((resolve) => setTimeout(resolve, 60));
    });
  await enter(field("row 40010"));
  await wait();
  await paste(Array.from({ length: 300 }, (_, at) => `貼り付け ${at + 1}`).join("\n"));
  await press("300 行を追加", dialog());
  await hasRows(50_300);
  await wait();
  expect(rows().scrollTop).toBe((40_010 + 299) * 50);
  await scroll();
  expect(above()).toBe("貼り付け 300");
  await write("続き");
  expect(above()).toBe("続き");
  for (const count of [50_300, 50_000]) {
    await press("元に戻す");
    await hasRows(count);
  }
  await wait();
  await scroll();
  expect(above()).toBe("台詞 40010");
});

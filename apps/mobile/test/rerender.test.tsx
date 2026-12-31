// @vitest-environment jsdom
import type { Slots } from "@viiiv/ui-tree";
import { act } from "react";
import { createRoot } from "react-dom/client";
import { afterEach, beforeAll, beforeEach, expect, test, vi } from "vitest";

import { App } from "../App";
import type { createMock } from "../src/mock";
import { clipboard } from "./expo";
import { alerts, scrolls } from "./react-native";

const { renders, captured } = vi.hoisted(() => ({
  renders: [] as number[],
  captured: {} as { slots?: Slots; host?: ReturnType<typeof createMock> },
}));

// Each row component asks once per render whether the person is there.
vi.mock(import("@viiiv/client"), async (load) => {
  const client = await load();
  return {
    ...client,
    useIsSelected(selection, id) {
      if (selection === captured.host?.selection) renders.push(id);
      return client.useIsSelected(selection, id);
    },
    useSlot(slots, key) {
      captured.slots = slots;
      return client.useSlot(slots, key);
    },
  };
});

vi.mock(import("../src/mock"), async (load) => {
  const mock = await load();
  return {
    ...mock,
    createMock() {
      captured.host = mock.createMock();
      return captured.host;
    },
  };
});

const container = document.body.appendChild(document.createElement("div"));
const row = (id: number) => container.querySelectorAll<HTMLButtonElement>("[data-row]")[id - 1]!;

const button = (label: string) =>
  [...container.querySelectorAll("button")].find((found) => found.textContent === label)!;

const press = (label: string) =>
  act(async () => {
    button(label).click();
    await vi.runAllTimersAsync();
  });
const hold = (id: number) =>
  act(async () => void row(id).dispatchEvent(new MouseEvent("contextmenu", { bubbles: true })));
const field = (label: string) =>
  container.querySelector<HTMLInputElement>(`:is(input, textarea)[aria-label="${label}"]`)!;
const type = (label: string, text: string) =>
  act(async () => {
    const { set } = Object.getOwnPropertyDescriptor(Object.getPrototypeOf(field(label)), "value")!;
    set!.call(field(label), text);
    field(label).dispatchEvent(new Event("input", { bubbles: true }));
  });
const settle = () => act(async () => void (await vi.runAllTimersAsync()));
const leave = async (label: string) => {
  await act(async () => void field(label).dispatchEvent(new Event("focusout", { bubbles: true })));
  await settle();
};
const enter = async (label: string) => {
  const key = new KeyboardEvent("keydown", { key: "Enter", bubbles: true });
  await act(async () => void field(label).dispatchEvent(key));
  await settle();
};
const ids = (count: number) => captured.host!.rows.view().ids.slice(0, count);
const rendered = () => [...new Set(renders)].toSorted((a, b) => a - b);
const total = () => captured.host!.rows.view().total;

beforeAll(async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  vi.useFakeTimers();
  await act(async () => createRoot(container).render(<App />));
  await act(async () => button("サンプルデータで試す").click());
});

beforeEach(() => {
  renders.length = 0;
  scrolls.length = 0;
});

// Each test begins with the same Script and nothing selected.
afterEach(async () => {
  const host = captured.host!;
  host.playback.stop();
  for (let steps = 0; host.history.get().canUndo && steps < 20; steps++) {
    host.undo();
    await settle();
  }
  expect(host.history.get().canUndo).toBe(false);
  if (button("選択を解除")) await press("選択を解除");
  await act(async () => host.select(null));
  await settle();
});

test("selecting rows re-renders only the old and the new row", async () => {
  await act(async () => row(3).click());
  expect(renders.toSorted((a, b) => a - b)).toEqual([1, 3]);
  renders.length = 0;
  await act(async () => row(70).click());
  expect(renders.toSorted((a, b) => a - b)).toEqual([3, 70]);
  expect(field("台詞").value).toContain("70 行目");
});

test.each([
  ["accepted", "edited"],
  ["rejected", ""],
])("%s input re-renders no other row", async (_, text) => {
  const slots = captured.slots!;
  await act(async () => slots.input("text:5", text));
  await act(async () => {
    void slots.commit("text:5");
    await vi.runAllTimersAsync();
  });
  expect(new Set(renders)).toEqual(new Set([5]));
  expect(slots.get("text:5")?.state).toBe(text === "" ? "rejected" : undefined);
  expect(row(5).textContent).toBe(text || "（空）");
});

test("a row changed by the Host re-renders no other row", async () => {
  await act(async () => captured.host!.put({ id: 7, text: "from the Host" }));
  expect(new Set(renders)).toEqual(new Set([7]));
  expect(row(7).textContent).toBe("from the Host");
});

test("only the window is loaded out of 50,000 rows", () => {
  const { rows } = captured.host!;
  expect(rows.view().total).toBe(50_000);
  expect(rows.view().ids).toHaveLength(100);
});

test("lines are written one after another below the selected one", async () => {
  await act(async () => row(9).click());
  await press("行を追加");
  expect(container.textContent).toContain("「これは 9 行目の台詞です。」の下");
  renders.length = 0;
  await type("次の行", "一つめ");
  await enter("次の行");
  await type("次の行", "二つめ");
  await enter("次の行");
  expect(total()).toBe(50_002);
  expect([9, 10, 11, 12].map((at) => row(at).textContent)).toEqual([
    "これは 9 行目の台詞です。",
    "一つめ",
    "二つめ",
    "これは 10 行目の台詞です。",
  ]);
  expect(rendered().every((id) => id > 50_000)).toBe(true);
  await press("元に戻す");
  expect(total()).toBe(50_001);
  await press("やり直す");
  expect(total()).toBe(50_002);
});

test("a section and a line go to the start and to the end", async () => {
  await press("先頭へ");
  await press("区切り");
  await type("次の行", "第一章");
  await press("追加");
  expect(row(1).textContent).toBe("第一章");
  expect(captured.host!.rows.get(ids(1)[0]!)?.kind).toBe("section");
  await press("末尾へ");
  await type("次の行", "おわり");
  await press("追加");
  expect(total()).toBe(50_002);
  expect(scrolls.at(-1)).toBe("end");
});

test("a line in the middle gets the speaker of the one before it", async () => {
  const host = captured.host!;
  await act(async () => row(3).click());
  await settle();
  await press("B");
  expect(row(3).textContent).toContain("B");
  await press("行を追加");
  await type("次の行", "続き");
  await enter("次の行");
  expect(row(4).textContent).toBe("続きB");
  expect(host.rows.view().ids[4]).toBe(4);
});

test("a time is typed, refused if it is malformed and shown in the row", async () => {
  await act(async () => row(2).click());
  await settle();
  renders.length = 0;
  await type("開始", "1:02.5");
  await leave("開始");
  expect(field("開始").value).toBe("1:02.500");
  expect(row(2).textContent).toContain("1:02.500–");
  await type("終了", "0:10");
  await leave("終了");
  expect(captured.slots!.get("endMs:2")?.state).toBe("rejected");
  await press("破棄");
  expect(field("終了").value).toBe("");
  expect(rendered()).toEqual([2]);
});

test("picked rows change together and one undo takes it back", async () => {
  await hold(2);
  await hold(5);
  expect(rendered()).toEqual([2, 3, 4, 5]);
  expect(container.textContent).toContain("4 行");
  await settle();
  await press("A");
  expect([2, 3, 4, 5].map((at) => row(at).textContent!.endsWith("A"))).toEqual(Array(4).fill(true));
  await act(async () => row(5).click());
  await press("B");
  expect(row(5).textContent).toContain("A");
  await act(async () => row(5).click());
  await settle();
  expect(container.textContent).toContain("混在");
  await press("元に戻す");
  await press("元に戻す");
  expect(row(2).textContent).not.toMatch(/[AB]$/);
  await press("コピー");
  expect(clipboard.text.split("\n")).toHaveLength(4);
  await press("複製");
  expect(ids(9)).toEqual([1, 2, 3, 4, 5, ...ids(9).slice(5)]);
  expect(total()).toBe(50_004);
  await press("元に戻す");
  await press("結合");
  expect(total()).toBe(49_997);
  await press("元に戻す");
  await hold(2);
  await hold(5);
  await press("削除");
  expect(ids(2)).toEqual([1, 6]);
  await press("元に戻す");
  expect(total()).toBe(50_000);
});

test("moving takes two steps and re-renders only the moved rows", async () => {
  await hold(2);
  await hold(3);
  await press("移動…");
  await act(async () => row(6).click());
  await settle();
  expect(ids(3)).toEqual([1, 2, 3]);
  renders.length = 0;
  await press("ここに移動");
  expect(ids(7)).toEqual([1, 4, 5, 6, 2, 3, 7]);
  expect(rendered()).toEqual([2, 3]);
  await press("元に戻す");
  expect(ids(7)).toEqual([1, 2, 3, 4, 5, 6, 7]);
  await press("選択を解除");
});

test("a line moves by one place and to the start", async () => {
  await act(async () => row(3).click());
  await press("その他");
  await press("上に移動");
  expect(ids(3)).toEqual([1, 3, 2]);
  await press("下に移動");
  expect(ids(3)).toEqual([1, 2, 3]);
  await press("移動…");
  await press("先頭へ");
  expect(ids(3)).toEqual([3, 1, 2]);
  expect(container.textContent).not.toContain("移動中");
});

test("a change of somebody else is shown beside mine until a person chooses", async () => {
  const [host, slots] = [captured.host!, captured.slots!];
  await act(async () => row(4).click());
  for (const [choice, text] of [
    ["相手の変更を使う", "相手"],
    ["自分の変更を残す", "自分"],
  ] as const) {
    await type("台詞", "自分");
    await act(async () => host.put({ id: 4, text: "相手" }));
    await leave("台詞");
    expect(slots.get("text:4")?.state).toBe("rejected");
    expect(row(4).textContent).toContain("競合");
    expect(container.textContent).toContain("ほかの人がこの行を変更しました");
    await press(choice);
    expect(slots.get("text:4")).toBeUndefined();
    expect(host.rows.get(4)?.text).toBe(text);
    expect(row(4).textContent).not.toContain("競合");
  }
});

test("a text far away is found, shown and replaced", async () => {
  await press("検索");
  await type("検索", "これは 40000 行目");
  await press("次へ");
  expect(container.textContent).toContain("1/1");
  expect(captured.host!.selection.get()).toBe(40_000);
  expect(scrolls.at(-1)).toBeGreaterThan(39_000 * 56);
  await press("置換");
  await type("置換後の文字", "四万");
  await press("すべて置換");
  expect(captured.host!.rows.get(40_000)?.text).toBe("四万の台詞です。");
  await press("元に戻す");
  expect(captured.host!.rows.get(40_000)?.text).toBe("これは 40000 行目の台詞です。");
});

test("a speaker is added from the voices of the plugins", async () => {
  await act(async () => row(1).click());
  await settle();
  await press("話者を追加");
  await settle();
  const voice = [...container.querySelectorAll("button")].find((it) =>
    it.textContent!.startsWith("CC"),
  )!;
  await act(async () => voice.click());
  for (const name of ["Alice", "Bob"]) {
    await type("検索するか、名前を入力", name);
    await enter("検索するか、名前を入力");
  }
  await press("3 件を追加");
  expect(button("Bob")).toBeDefined();
  await press("C");
  expect(row(1).textContent).toContain("C");
});

const step = (ms: number) => act(async () => void (await vi.advanceTimersByTimeAsync(ms)));
const pressNow = (label: string) => act(async () => button(label).click());
const isHeard = (id: number) => row(id).textContent!.includes("♪");

test("playing marks the line that is heard, and re-renders only the old and the new one", async () => {
  const { playback } = captured.host!;
  await pressNow("再生");
  await step(100);
  expect([1, 2, 3].map(isHeard)).toEqual([true, false, false]);
  expect(rendered()).toEqual([1]);
  renders.length = 0;
  await step(2_000);
  expect([1, 2, 3].map(isHeard)).toEqual([false, true, false]);
  expect(rendered()).toEqual([1, 2]);
  renders.length = 0;
  // The time goes on many times a second, which is nothing to the rows.
  await step(1_000);
  expect(playback.position.get()).toBeGreaterThan(2_900);
  expect(renders).toEqual([]);
  await pressNow("一時停止");
  const { position } = playback;
  const at = position.get();
  await step(3_000);
  expect(position.get()).toBe(at);
  await pressNow("停止");
  expect(position.get()).toBe(0);
  expect(isHeard(2)).toBe(false);
});

test("a Script is played from the selected line, and the list follows it", async () => {
  await act(async () => row(40).click());
  await pressNow("ここから再生");
  await step(100);
  expect(captured.host!.playback.current.get()).toBe(40);
  scrolls.length = 0;
  // The list of the test has no height, so no row is on the screen.
  await step(2_000);
  expect(captured.host!.playback.current.get()).toBe(41);
  await act(async () => captured.host!.playback.playFrom(30_000));
  await step(100);
  expect(captured.host!.playback.line.get()?.index).toBe(29_999);
});

test("the timeline and the playback move each other", async () => {
  await pressNow("タイムライン");
  await step(500);
  const slots = captured.slots!;
  const position = "plugin:bottom-panel::mock-timeline:position";
  await pressNow("再生");
  await step(2_100);
  expect(slots.get(position)?.value).toBe(captured.host!.playback.position.get());
  await act(async () => slots.input(position, 6_000));
  await act(async () => void slots.commit(position));
  await step(100);
  expect(captured.host!.playback.current.get()).toBe(4);
  expect(isHeard(4)).toBe(true);
  await pressNow("停止");
  await pressNow("タイムライン");
  expect(field("次の行")).toBeDefined();
});

test("voices are updated, one fails with its reason and is tried again", async () => {
  await press("音声 3 件を更新");
  expect(container.textContent).toContain("音声 1 件が失敗");
  const failed = [...container.querySelectorAll("button")].find((it) =>
    it.textContent!.startsWith("音声 1 件が失敗"),
  )!;
  await act(async () => failed.click());
  await settle();
  expect(captured.host!.selection.get()).toBe(40);
  await press("再試行");
  expect(container.textContent).not.toContain("失敗");
  expect(captured.host!.voices.get()).toMatchObject({ missing: 0, failed: null });
});

test("suggestions are listed, and one undo takes back all that were accepted", async () => {
  const { review, rows } = captured.host!;
  expect(review.get()).toMatchObject({ issues: 1_000, suggestions: 1_000 });
  expect(row(50).textContent).toContain("!1");
  expect(row(25).textContent).toContain("✎1");
  await press("提案 1,000");
  expect(container.textContent).toContain("もっと強く言い切ります");
  // Only a part of the list is loaded, and no row of the Script hears of it.
  expect(captured.host!.notes.get()?.notes).toHaveLength(100);
  expect(renders).toEqual([]);
  await press("採用");
  expect(rows.get(25)?.text).toBe("これは 25 行目の台詞です!");
  expect(rendered()).toEqual([25]);
  await press("すべて採用");
  expect(rows.get(75)?.text).toBe("これは 75 行目の台詞です!");
  expect(review.get()).toMatchObject({ issues: 1_000, suggestions: 0 });
  expect(rendered()).toEqual([25, 75]);
  expect(container.textContent).toContain("提案はありません");
  await press("元に戻す");
  expect(review.get().suggestions).toBe(999);
  await press("提案 999");
});

test("what is said about a line is answered there, and is gone once its text is another", async () => {
  await act(async () => row(50).click());
  await settle();
  expect(container.textContent).toContain("この行をもう一度確認してください");
  await type("台詞", "直した");
  expect(container.textContent).not.toContain("この行をもう一度確認してください");
  await leave("台詞");
  expect(row(50).textContent).toBe("直した");
  expect(captured.host!.review.get().issues).toBe(999);
  await act(async () => row(100).click());
  await settle();
  await press("却下");
  expect(row(100).textContent).not.toContain("!1");
  expect(captured.host!.review.get().issues).toBe(998);
});

test("several lines are pasted at once, each with its speaker", async () => {
  if (button("末尾へ")) await press("末尾へ");
  await type("次の行", "A：おはよう\nボブ：やあ\n# 第二章");
  await settle();
  expect(container.textContent).toContain("新しい話者");
  await press("3 件を追加");
  expect(total()).toBe(50_003);
  expect(field("次の行").value).toBe("");
  const { rows } = captured.host!;
  await act(async () => captured.host!.show(49_990, 13));
  await settle();
  const last = rows.view().ids.slice(-3);
  expect(last.map((id) => rows.get(id)?.text)).toEqual(["おはよう", "やあ", "第二章"]);
  await act(async () => captured.host!.show(0, 100));
  await settle();
});

test("the whole Script is changed as one text after a look, and one undo takes it back", async () => {
  const { rows, history } = captured.host!;
  const label = "台本テキスト";
  await press("テキストで編集");
  const own = field(label).value;
  expect(own.split("\n")).toHaveLength(50_000);
  await press("変更を確認");
  expect(container.textContent).toContain("変更はありません");
  expect(button("すべて適用").disabled).toBe(true);

  await type(label, `だれか：x\n${own}`);
  await press("変更を確認");
  expect(container.textContent).toContain("「だれか」という話者はいません");
  expect(button("すべて適用").disabled).toBe(true);
  expect(history.get().canUndo).toBe(false);

  await type(label, own.replace(/^.*\n.*\n/, "# 序章\nA：はじめ\n"));
  await press("変更を確認");
  expect(container.textContent).toContain("追加 1 行、変更 1 行、削除 1 行");
  await press("キャンセル");
  expect(alerts.pop()!.title).toBe("編集したテキストを破棄しますか？");
  await press("すべて適用");
  expect(field(label)).toBeNull();
  expect(rows.get(rows.view().ids[0]!)).toMatchObject({ kind: "section", text: "序章" });
  await press("元に戻す");
  expect(total()).toBe(50_000);
  expect(ids(2)).toEqual([1, 2]);
  expect(history.get().canUndo).toBe(false);
});

test("the outline leads to a section far away", async () => {
  await press("先頭へ");
  await press("区切り");
  await type("次の行", "第一章");
  await press("追加");
  await press("アウトライン");
  const entry = [...container.querySelectorAll("button")].find(
    (it) => it.textContent === "1第一章",
  )!;
  await act(async () => entry.click());
  await settle();
  expect(captured.host!.selection.get()).toBe(ids(1)[0]);
});

test("an export that fails is tried again, and its end is told", async () => {
  await pressNow("書き出し");
  await step(500);
  const target = [...container.querySelectorAll("button")].filter(
    (it) => it.textContent === "書き出し",
  );
  await act(async () => target.at(-1)!.click());
  await step(500);
  expect(container.textContent).toMatch(/書き出し.*\d+%/);
  await settle();
  expect(container.textContent).toContain("mock.wav");
  await press("再試行");
  expect(captured.host!.exporting.get()).toMatchObject({ state: "done", number: 2 });
  expect(container.textContent).toContain("書き出しが完了しました");
  await press("閉じる");
  expect(renders).toEqual([]);
  expect(alerts).toEqual([]);
});

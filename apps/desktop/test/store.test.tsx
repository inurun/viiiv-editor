// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { COMMAND_WARNING } from "@viiiv/client";
import { act } from "react";
import { createRoot } from "react-dom/client";
import { beforeAll, expect, test, vi } from "vitest";

// Loaded on the first request otherwise, which takes too long on a busy machine.
import "../src/devHost";
import { StoreView } from "../src/StoreView";

const container = document.body.appendChild(document.createElement("div"));
const text = () => container.textContent;
const shows = (expected: string) =>
  act(() => vi.waitFor(() => expect(text()).toContain(expected), 3_000));
const section = (label: string) => container.querySelector<HTMLElement>(`[aria-label="${label}"]`)!;

async function press(label: string, within: HTMLElement = container) {
  const buttons = [...within.querySelectorAll("button")];
  const button = buttons.find((found) => found.textContent === label);
  if (!button) throw new Error(`no button ${label} in ${within.textContent}`);
  await act(async () => button.click());
}

beforeAll(async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  const queries = { retry: false, staleTime: Infinity };
  const client = new QueryClient({ defaultOptions: { queries } });
  await act(async () =>
    createRoot(container).render(
      <QueryClientProvider client={client}>
        <StoreView />
      </QueryClientProvider>,
    ),
  );
  await shows("入っている Plugin");
});

test("opening the store asks for the catalog and shows every tier", async () => {
  expect(text()).toContain("一覧を取得していません");
  await act(async () => {
    container.querySelector("details")!.open = true;
  });
  await shows("一覧は最新です");
  expect(section("viiiv.plain-speaker").textContent).toContain("標準");
  for (const tier of ["公式", "確認済み", "第三者"]) {
    expect(section(tier).querySelectorAll("button")).toHaveLength(1);
  }
});

test("an update that asks for more is approved again before anything is granted", async () => {
  await press("入れる", section("確認済み"));
  await shows("pitch のデータを読む");
  const plugin = () => section("com.example.verified");
  await press("許可する", plugin());
  await vi.waitFor(() => expect(plugin().textContent).not.toContain("次の許可が必要です"));
  await press("0.2.0 に更新", plugin());
  await shows("speed のデータを読む");
  expect(plugin().querySelectorAll("li")).toHaveLength(1);
  // Two built-in plugins wait too.
  expect(text()).toContain("許可待ち 3");
  await press("無効にする", plugin());
  await vi.waitFor(() => expect(text()).toContain("許可待ち 2"));
  await press("削除", plugin());
  expect(plugin().textContent).toContain("台本に保存したデータは残ります");
  await press("削除（実行）", plugin());
  await vi.waitFor(() => expect(plugin()).toBeNull());
});

test("a third-party plugin is installed only after a warning", async () => {
  await press("入れる", section("第三者"));
  expect(section("第三者").textContent).toContain("中身を確かめていません");
  await press("やめる", section("第三者"));
  expect(section("第三者").textContent).not.toContain("中身を確かめていません");

  const outside = () => section("ストア外から入れる");
  const input = outside().querySelector("input")!;
  const setValue = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!;
  const enter = (from: string) =>
    act(async () => {
      setValue.call(input, from);
      input.dispatchEvent(new Event("input", { bubbles: true }));
    });
  await enter("http://example.com/a.wasm");
  await press("ストア外から入れる", outside());
  await press("ストア外から入れる（実行）", outside());
  await shows("not an https URL");
  await enter("/plugins/a.wasm");
  await press("ストア外から入れる", outside());
  await press("ストア外から入れる（実行）", outside());
  await shows("第三者・ストア外");
  const asked = section("com.example.sideloaded");
  expect(asked.textContent).toContain("外部プログラムを実行する：ffmpeg");
  expect(asked.querySelector('[role="alert"]')!.textContent).toBe(COMMAND_WARNING);
  await press("許可する", asked);
  await vi.waitFor(() => expect(asked.textContent).not.toContain(COMMAND_WARNING));
});

const app = () => section("viiiv 本体");

test("a new version of the app is shown and applied after a confirmation", async () => {
  expect(app().textContent).toContain("viiiv 0.0.0");
  expect(app().textContent).toContain("0.1.0 に更新できます");
  await press("0.1.0 に更新", app());
  expect(app().textContent).toContain("再起動します");
  await press("0.1.0 に更新（実行）", app());
  await vi.waitFor(() => expect(app().textContent).toContain("最新です"));
  expect(app().textContent).toContain("viiiv 0.1.0");
});

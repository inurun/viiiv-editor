// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { COMMAND_WARNING } from "@viiiv/client";
import { act } from "react";
import { createRoot } from "react-dom/client";
import { beforeAll, expect, test, vi } from "vitest";

// Loaded on the first request otherwise, which takes too long on a busy machine.
import "../src/devHost";
import { PluginsScreen } from "../src/screens/PluginsScreen";
import { SettingsScreen } from "../src/screens/SettingsScreen";
import { StoreScreen } from "../src/screens/StoreScreen";

const container = document.body.appendChild(document.createElement("div"));
const text = () => container.textContent;
const shows = (expected: string) =>
  act(() => vi.waitFor(() => expect(text()).toContain(expected), 3_000));
const section = (label: string) => container.querySelector<HTMLElement>(`[aria-label="${label}"]`)!;
const dialog = () => document.querySelector<HTMLElement>("[role=dialog], [role=alertdialog]")!;

async function press(label: string, within: ParentNode = container) {
  const buttons = [...within.querySelectorAll("button")];
  const button = buttons.find((found) => found.textContent === label);
  if (!button) throw new Error(`no button ${label} in ${within.textContent}`);
  await act(async () => button.click());
}

const toggle = (within: ParentNode) =>
  act(async () => within.querySelector<HTMLElement>("[role=switch]")!.click());

beforeAll(async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  const queries = { retry: false, staleTime: Infinity };
  const client = new QueryClient({ defaultOptions: { queries } });
  await act(async () =>
    createRoot(container).render(
      <QueryClientProvider client={client}>
        <PluginsScreen isOnline query="" workspace={null} />
        <StoreScreen query="" />
        <SettingsScreen back={() => {}} isElsewhere={false} shared={null} />
      </QueryClientProvider>,
    ),
  );
  await act(() => vi.waitFor(() => expect(section("入っている Plugin")).not.toBeNull(), 3_000));
});

test("opening the store asks for the catalog and shows every tier", async () => {
  await shows("一覧は最新です");
  expect(section("入っている Plugin").textContent).toContain("プレーン話者");
  for (const tier of ["公式", "確認済み", "第三者"]) {
    expect(section(tier).querySelectorAll("article").length).toBeGreaterThan(0);
  }
  await press("公式");
  expect(section("第三者")).toBeNull();
  await press("すべて");
  expect(section("第三者")).not.toBeNull();
});

test("an update that asks for more is approved again before anything is granted", async () => {
  await press("入れる", section("com.example.verified"));
  const plugin = () => section("入っている Plugin").querySelector(`[aria-label*=verified]`)!;
  // The access is asked for as soon as the plugin is there.
  await act(() => vi.waitFor(() => expect(dialog()).not.toBeNull()));
  expect(plugin().textContent).toContain("許可が必要です");
  expect(dialog().textContent).toContain("pitch のデータを読む");
  await press("許可する", dialog());
  await vi.waitFor(() => expect(plugin().textContent).not.toContain("許可が必要です"));

  await press("確認済みの例確認済みの例の説明", plugin());
  const detail = () => section("com.example.verified");
  expect(detail().textContent).toContain("許可を取り消す");
  await press("0.2.0 に更新", detail());
  await shows("許可が必要です");
  await press("許可を確認", detail());
  expect(dialog().querySelectorAll("li")).toHaveLength(1);
  expect(dialog().textContent).toContain("speed のデータを読む");
  await act(async () => dialog().querySelector<HTMLElement>("[aria-label=閉じる]")!.click());

  await toggle(detail());
  await vi.waitFor(() => expect(detail().textContent).not.toContain("許可を確認"));
  await press("削除", detail());
  expect(dialog().textContent).toContain("台本に保存したデータは残ります");
  await press("削除（実行）", dialog());
  await vi.waitFor(() => expect(section("入っている Plugin")).not.toBeNull());
  expect(section("入っている Plugin").textContent).not.toContain("確認済みの例");
});

test("a third-party plugin is installed only after a warning", async () => {
  await press("入れる", section("第三者"));
  expect(dialog().textContent).toContain("中身を確かめていません");
  await press("やめる", dialog());
  await vi.waitFor(() => expect(dialog()).toBeNull());

  await press("ストア外から入れる");
  const setValue = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!;
  async function sideload(from: string) {
    const input = dialog().querySelector("input")!;
    await act(async () => {
      setValue.call(input, from);
      input.dispatchEvent(new Event("input", { bubbles: true }));
    });
    await press("入れる", dialog());
  }
  expect(dialog().textContent).toContain("中身を確かめていません");
  await sideload("http://example.com/a.wasm");
  await vi.waitFor(() => expect(dialog().textContent).toContain("not an https URL"));
  await sideload("/plugins/a.wasm");
  await act(() => vi.waitFor(() => expect(dialog()?.textContent).toContain("第三者・ストア外")));
  const asked = () => section("com.example.sideloaded");
  expect(dialog().textContent).toContain("外部プログラムを実行する：ffmpeg");
  expect(dialog().querySelector('[role="alert"]')!.textContent).toBe(COMMAND_WARNING);
  await press("許可する", dialog());
  await vi.waitFor(() => expect(asked().textContent).not.toContain("許可が必要です"));
});

const app = () => section("viiiv 本体");

test("a new version of the app is shown and applied after a confirmation", async () => {
  const tab = [...container.querySelectorAll<HTMLElement>("[role=tab]")].find(
    ({ textContent }) => textContent === "更新",
  )!;
  await act(async () => tab.click());
  expect(app().textContent).toContain("viiiv 0.0.0");
  expect(app().textContent).toContain("0.1.0 に更新できます");
  await press("0.1.0 に更新", app());
  expect(dialog().textContent).toContain("再起動します");
  await press("0.1.0 に更新（実行）", dialog());
  await vi.waitFor(() => expect(app().textContent).toContain("最新です"));
  expect(app().textContent).toContain("viiiv 0.1.0");
});

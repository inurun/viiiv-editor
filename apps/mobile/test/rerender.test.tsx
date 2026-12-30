// @vitest-environment jsdom
import type { Slots } from "@viiiv/ui-tree";
import { act } from "react";
import { createRoot } from "react-dom/client";
import { beforeAll, beforeEach, expect, test, vi } from "vitest";

import { App } from "../App";
import type { createMock } from "../src/mock";

const { renders, captured } = vi.hoisted(() => ({
  renders: [] as number[],
  captured: {} as { slots?: Slots; host?: ReturnType<typeof createMock> },
}));

// Each row component calls useIsSelected exactly once per render.
vi.mock(import("@viiiv/client"), async (load) => {
  const client = await load();
  return {
    ...client,
    useIsSelected(selection, id) {
      renders.push(id);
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
const total = () => captured.host!.rows.view().total;

beforeAll(async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  vi.useFakeTimers();
  await act(async () => createRoot(container).render(<App />));
  await act(async () => button("サンプルデータで試す").click());
});

beforeEach(() => {
  renders.length = 0;
});

test("selecting rows re-renders only the old and the new row", async () => {
  await act(async () => row(3).click());
  expect(renders.toSorted((a, b) => a - b)).toEqual([1, 3]);
  renders.length = 0;
  await act(async () => row(70).click());
  expect(renders.toSorted((a, b) => a - b)).toEqual([3, 70]);
  expect(container.querySelector("input")!.value).toContain("70 行目");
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
  expect(row(5).textContent).toBe(`5 ${text}`);
});

test("a row changed by the Host re-renders no other row", async () => {
  await act(async () => captured.host!.put({ id: 7, text: "from the Host" }));
  expect(new Set(renders)).toEqual(new Set([7]));
  expect(row(7).textContent).toBe("7 from the Host");
});

test("only the window is loaded out of 50,000 rows", () => {
  const { rows } = captured.host!;
  expect(rows.view().total).toBe(50_000);
  expect(rows.view().ids).toHaveLength(100);
});

test("a row is added after the selected one, removed by undo and added again by redo", async () => {
  await act(async () => row(9).click());
  renders.length = 0;
  await press("行を追加");
  expect(total()).toBe(50_001);
  expect(row(10).textContent).toBe("50003 ");
  await press("元に戻す");
  expect(total()).toBe(50_000);
  await press("やり直す");
  expect(total()).toBe(50_001);
  expect(new Set(renders)).toEqual(new Set([50_003, 100]));
});

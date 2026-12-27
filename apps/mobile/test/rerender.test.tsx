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

beforeAll(async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  vi.useFakeTimers();
  await act(async () => createRoot(container).render(<App />));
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
  expect(container.querySelector("input")!.value).toContain("70行目");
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

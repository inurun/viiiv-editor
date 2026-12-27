// @vitest-environment jsdom
import { act } from "react";
import { createRoot } from "react-dom/client";
import { beforeAll, beforeEach, expect, test, vi } from "vitest";

import { App } from "../src/App";

const TOTAL = 50_000;
const WINDOW = 100;

const { renders, edited } = vi.hoisted(() => ({
  renders: [] as number[],
  edited: new Map<number, string>(),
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
  };
});

const hostRow = (id: number) => ({
  id,
  kind: "line",
  text: edited.get(id) ?? `line ${id}`,
  pitch: null,
  speed: null,
});

vi.hoisted(() => vi.stubGlobal("__TAURI_INTERNALS__", {}));

vi.mock("@tauri-apps/api/core", () => {
  return {
    async invoke(
      command: string,
      args: { start: number; count: number; id: number; text: string },
    ) {
      if (command === "window") {
        const rows = Array.from({ length: args.count }, (_, at) => hostRow(args.start + at + 1));
        return { start: args.start, total: TOTAL, rows };
      }
      if (command === "row") return hostRow(args.id);
      if (command === "set_text") {
        if (args.text === "") throw new Error("empty");
        edited.set(args.id, args.text);
      }
    },
  };
});

const container = document.body.appendChild(document.createElement("div"));
const field = (id: number) =>
  container.querySelector<HTMLInputElement>(`[aria-label="row ${id}"]`)!;
const settle = (run: () => void) =>
  act(async () => {
    run();
    await new Promise((resolve) => setTimeout(resolve));
  });

function type(id: number, text: string) {
  const setValue = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!;
  setValue.call(field(id), text);
  field(id).dispatchEvent(new Event("input", { bubbles: true }));
}

const enter = (id: number) =>
  field(id).dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));

beforeAll(async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  HTMLCanvasElement.prototype.getContext = () => null;
  await act(async () => createRoot(container).render(<App />));
  await settle(() => container.querySelector("form")!.requestSubmit());
});

beforeEach(() => {
  renders.length = 0;
});

test("only the window is rendered out of 50,000 rows", () => {
  expect(container.textContent).toContain(`${TOTAL} 行`);
  expect(container.querySelectorAll(".row")).toHaveLength(WINDOW);
});

test("selecting rows re-renders only the old and the new row", async () => {
  await settle(() => field(3).focus());
  expect(renders).toEqual([3]);
  renders.length = 0;
  await settle(() => field(70).focus());
  expect(renders.toSorted((a, b) => a - b)).toEqual([3, 70]);
  expect(container.querySelector(".selected")!.contains(field(70))).toBe(true);
});

test.each([
  ["accepted", "edited"],
  ["rejected", ""],
])("%s input re-renders no other row", async (_, text) => {
  await settle(() => field(5).focus());
  renders.length = 0;
  await settle(() => type(5, text));
  await settle(() => enter(5));
  expect(new Set(renders)).toEqual(new Set([5]));
  expect(field(5).value).toBe(text);
  expect(container.querySelector(".rows button") !== null).toBe(text === "");
});

test("a row changed by the Host re-renders no other row", async () => {
  edited.set(7, "from the Host");
  const undo = [...container.querySelectorAll("button")].find((b) => b.textContent === "元に戻す")!;
  await settle(() => undo.click());
  expect(new Set(renders)).toEqual(new Set([7]));
  expect(field(7).value).toBe("from the Host");
});

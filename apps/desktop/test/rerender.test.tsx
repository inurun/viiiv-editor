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
});

const host = vi.hoisted(() => ({
  speed: 0.5,
  sent: [] as unknown[],
  people: [] as unknown[],
  tell: (() => {}) as (news: string) => void,
  panelGate: Promise.resolve() as Promise<unknown>,
}));

const panel = (id: number) => ({
  ver: 2,
  view: { surface: "inspector", row: id },
  row: hostRow(id),
  plugins: [
    {
      plugin: "test.plugin",
      tree: [
        { id: "root", parent: null, kind: "stack", direction: "column" },
        { id: "text", parent: "root", kind: "text", text: `panel ${id}` },
        {
          id: "speed",
          parent: "root",
          kind: "slider",
          slot: "speed",
          value: host.speed,
          fallback: 0.5,
          min: 0,
          max: 1,
        },
      ],
      error: null,
      isStopped: false,
      isBusy: false,
    },
  ],
});

vi.hoisted(() => vi.stubGlobal("__TAURI_INTERNALS__", {}));

vi.mock("@tauri-apps/api/core", () => {
  return {
    Channel: class {
      constructor(readonly listener: (message: unknown) => void) {}
    },
    async invoke(
      command: string,
      args: {
        start: number;
        count: number;
        id: number;
        text: string;
        view: { row: number };
        value: number;
        changed: { listener: (message: unknown) => void };
      },
    ) {
      if (command === "subject") return { type: "project", id: "default" };
      if (command === "projects") {
        return [{ id: "default", name: "", path: null, scripts: ["default"] }];
      }
      if (command === "open_script") host.tell = args.changed.listener;
      if (command === "people") return host.people;
      if (command === "joined_hosts") return [];
      if (command === "window") {
        const rows = Array.from({ length: args.count }, (_, at) => hostRow(args.start + at + 1));
        return { ver: 1, start: args.start, total: TOTAL, rows };
      }
      if (command === "store") {
        const app = { version: "0.0.0", state: "unconfigured" };
        return { app, plugins: [], offers: [], catalog: { state: "unread" } };
      }
      if (command === "account") return { plan: "none", signIn: null, problem: null };
      if (command === "remote") {
        return { relay: null, link: { state: "off" }, devices: [], offer: null };
      }
      if (command === "panel") {
        await host.panelGate;
        return panel(args.view.row);
      }
      if (command === "plugin_slot") {
        host.sent.push(args);
        host.speed = args.value;
      }
      if (command === "search") return [{ index: 40_000, id: 40_001, text: "far" }];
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
  await act(() => vi.waitFor(() => expect(field(1)).not.toBeNull()));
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

test("somebody who moves re-renders only the rows that they leave and reach", async () => {
  for (const [row, changed] of [
    [11, [11]],
    [12, [11, 12]],
  ] as const) {
    renders.length = 0;
    host.people = [{ id: 1, name: "phone", role: "guest", row }];
    await settle(() => host.tell("people"));
    expect(renders.toSorted((a, b) => a - b)).toEqual(changed);
    expect(field(row).parentElement!.textContent).toContain("phone");
  }
  expect(field(11).parentElement!.textContent).not.toContain("phone");
});

test("moving a slider of a plugin re-renders no row and reaches the Host once", async () => {
  await settle(() => field(9).focus());
  renders.length = 0;
  const slider = container.querySelector<HTMLInputElement>("aside input[type=range]")!;
  const setValue = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!;
  for (const value of ["0.6", "0.7"]) {
    await act(async () => {
      setValue.call(slider, value);
      slider.dispatchEvent(new Event("input", { bubbles: true }));
    });
    expect(slider.value).toBe(value);
  }
  expect(host.sent).toEqual([]);
  await settle(() => slider.dispatchEvent(new Event("pointerup", { bubbles: true })));
  const change = {
    script: "default",
    view: { surface: "inspector", row: 9 },
    plugin: "test.plugin",
    slot: "speed",
    value: 0.7,
    base: 2,
  };
  expect(host.sent).toEqual([change]);
  expect(slider.value).toBe("0.7");
  expect(renders).toEqual([]);
});

test("the panel stays while a row outside the window is loaded", async () => {
  await settle(() => field(9).focus());
  const search = container.querySelector<HTMLFormElement>("form[role=search]")!;
  await settle(() => search.requestSubmit());
  const gate = Promise.withResolvers<void>();
  host.panelGate = gate.promise;
  const shown = () => container.querySelector<HTMLElement>("aside .panel");

  await settle(() => container.querySelector<HTMLElement>(".matches button")!.click());
  expect(shown()?.textContent).toContain("panel 9");
  expect(shown()?.hasAttribute("inert")).toBe(true);
  await settle(gate.resolve);
  expect(shown()?.textContent).toContain("panel 40001");
  expect(shown()?.hasAttribute("inert")).toBe(false);
});

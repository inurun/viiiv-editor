// @vitest-environment jsdom
import { act } from "react";
import { createRoot } from "react-dom/client";
import { beforeAll, beforeEach, expect, test, vi } from "vitest";

import { App } from "../src/App";

const TOTAL = 50_000;
const WINDOW = 100;

const { renders, edited, times } = vi.hoisted(() => ({
  renders: [] as number[],
  edited: new Map<number, string>(),
  times: new Map<number, object>(),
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
  ...(times.has(id) && { time: times.get(id) }),
});

const host = vi.hoisted(() => ({
  speed: 0.5,
  sent: [] as unknown[],
  people: [] as unknown[],
  tell: (() => {}) as (news: string) => void,
  panelGate: Promise.resolve() as Promise<unknown>,
  marks: "mark",
  insertGate: Promise.resolve() as Promise<unknown>,
}));

type View = { surface: string; row: number | null };

const PLUGIN = "test.plugin";
const root = { id: "root", parent: null, kind: "stack", direction: "column" };
const text = (shown: string) => ({ id: "text", parent: "root", kind: "text", text: shown });

function nodes({ surface, row }: View) {
  if (surface === "line-row") return [root, text(host.marks)];
  if (surface === "line-popover") {
    return [
      root,
      text("shorter"),
      { id: "take", parent: "root", kind: "button", label: "採用", action: "take" },
    ];
  }
  if (surface !== "inspector") return [root, text(`${surface} ${row}`)];
  const speed = { slot: "speed", value: host.speed, fallback: 0.5, min: 0, max: 1 };
  return [root, text(`panel ${row}`), { id: "speed", parent: "root", kind: "slider", ...speed }];
}

const panel = (view: View) => ({
  ver: 2,
  view,
  row: view.row === null ? null : hostRow(view.row),
  plugins: [{ plugin: PLUGIN, tree: nodes(view), error: null, isStopped: false, isBusy: false }],
});

const plugin = {
  id: PLUGIN,
  name: "Test",
  description: "",
  version: "0.1.0",
  tier: "built-in",
  surfaces: ["line-row", "line-popover", "line-form", "inspector", "bottom-panel"],
  isSideloaded: false,
  isEnabled: true,
  approved: [],
  pending: [],
  endpoints: [],
  update: null,
  movedTo: null,
};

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
        views: View[];
        time: object;
        texts: string[];
        after: number | null;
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
        return { ver: 1, start: args.start, total: TOTAL, rows, gone: [] };
      }
      if (command === "store") {
        const app = { version: "0.0.0", state: "unconfigured" };
        return { app, plugins: [plugin], offers: [], catalog: { state: "unread" } };
      }
      if (command === "account") return { plan: "none", signIn: null, problem: null };
      if (command === "remote") {
        return { relay: null, link: { state: "off" }, devices: [], offer: null };
      }
      if (command === "panels") {
        await host.panelGate;
        return args.views.map(panel);
      }
      if (command === "delete_rows") throw new Error("refused");
      if (command === "set_time") times.set(args.id, args.time);
      if (command === "plugin_action" || command === "insert_rows") host.sent.push(args);
      if (command === "insert_rows") {
        await host.insertGate;
        // As if the rows below were numbered anew.
        return (args.after ?? TOTAL) + args.texts.length;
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
const button = (label: string) =>
  [...document.querySelectorAll("button")].find(
    (found) => found.textContent === label || found.ariaLabel === label,
  )!;
const settle = (run: () => void) =>
  act(async () => {
    run();
    await new Promise((resolve) => setTimeout(resolve));
  });

const setValue = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!;

function type(input: HTMLInputElement, value: string) {
  setValue.call(input, value);
  input.dispatchEvent(new Event("input", { bubbles: true }));
}

const enter = (input: HTMLInputElement) =>
  input.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
const labeled = (label: string) =>
  document.querySelector<HTMLInputElement>(`input[aria-label="${label}"]`)!;

// The end of the Script is not loaded, so the form for a new line is opened below a row.
async function writeAfter(id: number) {
  await settle(() => field(id).focus());
  await act(async () => {
    enter(field(id));
    // The form gets the focus in the next frame.
    await new Promise((resolve) => setTimeout(resolve, 40));
  });
}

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
  expect(container.querySelector(`[aria-label="台本（${TOTAL} 行）"]`)).not.toBeNull();
  expect(container.querySelectorAll("[data-row]")).toHaveLength(WINDOW);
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
])("%s input re-renders no other row", async (_, value) => {
  await settle(() => field(5).focus());
  renders.length = 0;
  await settle(() => type(field(5), value));
  await writeAfter(5);
  expect(new Set(renders)).toEqual(new Set([5]));
  expect(field(5).value).toBe(value);
  expect(container.querySelector(".rows [role=alert]") !== null).toBe(value === "");
});

test("a row changed by the Host re-renders no other row", async () => {
  edited.set(7, "from the Host");
  await settle(() => button("元に戻す").click());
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
  const slider = container.querySelector<HTMLInputElement>(".inspector input[type=range]")!;
  for (const value of ["0.6", "0.7"]) {
    await act(async () => type(slider, value));
    expect(slider.value).toBe(value);
  }
  expect(host.sent).toEqual([]);
  await settle(() => slider.dispatchEvent(new Event("pointerup", { bubbles: true })));
  const change = {
    script: "default",
    view: { surface: "inspector", row: 9 },
    plugin: PLUGIN,
    slot: "speed",
    value: 0.7,
    base: 2,
  };
  expect(host.sent).toEqual([change]);
  expect(slider.value).toBe("0.7");
  expect(renders).toEqual([]);
});

test("the time of a line re-renders no other row", async () => {
  await settle(() => field(14).focus());
  renders.length = 0;
  await settle(() => type(labeled("開始"), "1.5"));
  await settle(() => enter(labeled("開始")));
  expect(times.get(14)).toEqual({ startMs: 1_500 });
  expect(labeled("開始").value).toBe("0:01.500");
  expect(new Set(renders)).toEqual(new Set([14]));

  await settle(() => type(labeled("終了"), "1"));
  await settle(() => enter(labeled("終了")));
  expect(field(14).parentElement!.textContent).toContain("終わりが始まりより前になります");
  const discard = field(14).parentElement!.querySelectorAll<HTMLElement>(".rejection button")[1]!;
  await settle(() => discard.click());
  expect(labeled("終了").value).toBe("");
  expect(new Set(renders)).toEqual(new Set([14]));
});

test("what plugins say about the lines re-renders no row", async () => {
  await settle(() => field(20).focus());
  renders.length = 0;
  host.marks = "another mark";
  await settle(() => host.tell("content"));
  expect(field(21).parentElement!.textContent).toContain("another mark");
  expect(renders).toEqual([]);
});

test("a suggestion is taken from the line without rendering any row", async () => {
  await settle(() => field(22).focus());
  renders.length = 0;
  host.sent.length = 0;
  await settle(() => button("提案 1").click());
  expect(document.querySelector(".popover")!.textContent).toContain("shorter");
  await settle(() => button("採用").click());
  expect(host.sent).toMatchObject([
    { view: { surface: "line-popover", row: 22 }, plugin: PLUGIN, action: "take" },
  ]);
  expect(renders).toEqual([]);
});

test("marking rows, writing the next one and moving the panels re-render no row", async () => {
  await settle(() => button("row 2 を選ぶ").click());
  await settle(() =>
    button("row 5 を選ぶ").dispatchEvent(
      new MouseEvent("click", { bubbles: true, shiftKey: true }),
    ),
  );
  expect(container.querySelector("[role=toolbar]")!.textContent).toContain("4 行");
  await settle(() => button("選択を解除").click());
  await writeAfter(8);
  renders.length = 0;
  await settle(() => type(labeled("次の行"), "next"));
  await settle(() => type(labeled("次の行"), ""));
  for (const label of [
    "Inspector",
    "Inspector",
    "下のパネルを閉じる",
    "下のパネルを開く",
    "サイドバー",
    "サイドバー",
  ]) {
    await settle(() => button(label).click());
  }
  await settle(() => button("台本の設定").click());
  expect(document.querySelector("[role=dialog]")).not.toBeNull();
  await settle(() => button("閉じる").click());
  expect(renders).toEqual([]);
});

test("a line that the Host refuses comes back to where it was written", async () => {
  const gate = Promise.withResolvers<void>();
  host.insertGate = gate.promise;
  await settle(() => type(labeled("次の行"), "lost?"));
  await settle(() => enter(labeled("次の行")));
  expect(labeled("次の行").value).toBe("");
  await settle(() => gate.reject("full"));
  expect(labeled("次の行").value).toBe("lost?");
  expect(document.querySelector(".toaster")!.textContent).toContain("full");
  host.insertGate = Promise.resolve();
});

const undo = (target: HTMLElement) => {
  const event = new KeyboardEvent("keydown", {
    key: "z",
    metaKey: true,
    bubbles: true,
    cancelable: true,
  });
  target.dispatchEvent(event);
  return event.defaultPrevented;
};

test("undo from the keyboard leaves the text that is being typed alone", async () => {
  await settle(() => field(30).focus());
  await settle(() => expect(undo(field(30))).toBe(true));
  await settle(() => type(field(30), "typing"));
  await settle(() => expect(undo(field(30))).toBe(false));
  await settle(() => expect(undo(labeled("次の行"))).toBe(false));
});

const shown = () => container.querySelector<HTMLElement>(".inspector .panels");

test("the panel stays while a row outside the window is loaded", async () => {
  await settle(() => field(9).focus());
  await settle(() => button("検索と置換").click());
  await settle(() => type(labeled("検索"), "far"));
  const gate = Promise.withResolvers<void>();
  host.panelGate = gate.promise;

  await settle(() =>
    container.querySelector<HTMLFormElement>("form[role=search]")!.requestSubmit(),
  );
  expect(shown()?.textContent).toContain("panel 9");
  expect(shown()?.hasAttribute("inert")).toBe(true);
  await settle(gate.resolve);
  expect(shown()?.textContent).toContain("panel 40001");
  expect(shown()?.hasAttribute("inert")).toBe(false);
});

test("the form of a line that is left leaves the rows below it in place", async () => {
  const list = container.querySelector<HTMLElement>(".rows")!;
  await settle(() => field(3).focus());
  list.scrollTop = 100;
  await settle(() => field(6).focus());
  expect(list.scrollTop).toBe(100 - 36);
  await settle(() => field(4).focus());
  expect(list.scrollTop).toBe(100 - 36);
});

test("writing below a line renders no other row, and Escape gives it up", async () => {
  await writeAfter(8);
  expect(field(8).closest(".entry")!.nextElementSibling!.contains(labeled("次の行"))).toBe(true);
  await settle(() => type(labeled("次の行"), "between"));
  host.sent.length = 0;
  await settle(() => enter(labeled("次の行")));
  expect(host.sent).toMatchObject([{ after: 8, kind: "line", texts: ["between"] }]);
  await settle(() =>
    labeled("次の行").dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true })),
  );
  expect(labeled("次の行")).toBeNull();
  expect(new Set(renders)).toEqual(new Set([4, 8]));
});

test("lines that are written quickly below a line keep their order", async () => {
  await writeAfter(8);
  host.sent.length = 0;
  const gate = Promise.withResolvers<void>();
  host.insertGate = gate.promise;
  for (const line of ["one", "two"]) {
    await settle(() => type(labeled("次の行"), line));
    await settle(() => enter(labeled("次の行")));
  }
  expect(host.sent).toMatchObject([{ after: 8, texts: ["one"] }]);
  await settle(gate.resolve);
  await settle(() => {});
  expect(host.sent).toMatchObject([
    { after: 8, texts: ["one"] },
    { after: 9, texts: ["two"] },
  ]);
});

test("rows stay marked when the Host does not delete them", async () => {
  await settle(() => button("row 2 を選ぶ").click());
  await settle(() => button("削除").click());
  expect(container.querySelector("[role=toolbar]")!.textContent).toContain("1 行");
  expect(document.querySelector(".toaster")!.textContent).toContain("refused");
  await settle(() => button("選択を解除").click());
});

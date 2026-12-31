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
  ...(host.notes.has(id) && { notes: host.notes.get(id) }),
  ...(times.has(id) && { time: times.get(id) }),
});

const host = vi.hoisted(() => ({
  speed: 0.5,
  sent: [] as unknown[],
  people: [] as unknown[],
  tell: (() => {}) as (news: string) => void,
  panelGate: Promise.resolve() as Promise<unknown>,
  marks: "mark",
  notes: new Map<number, object[]>(),
  review: { issues: 0, suggestions: 0, checks: [] as object[] },
  insertGate: Promise.resolve() as Promise<unknown>,
  order: Array.from({ length: 50_000 }, (_, at) => at + 1),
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
      { id: "take", parent: "root", kind: "button", label: "Apply", action: "take" },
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
  keepsSpeakers: false,
  shortcuts: [],
  isSideloaded: false,
  isEnabled: true,
  approved: [],
  pending: [],
  endpoints: [],
  programs: [],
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
        ids: number[];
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
        const rows = host.order.slice(args.start, args.start + args.count).map(hostRow);
        return {
          ver: 1,
          start: args.start,
          total: TOTAL,
          rows,
          gone: [],
          canUndo: true,
          canRedo: false,
          review: host.review,
          notices: [],
        };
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
      if (command === "move_rows") {
        host.sent.push(args);
        const moved = new Set(args.ids);
        const rest = host.order.filter((id) => !moved.has(id));
        rest.splice(rest.indexOf(args.after!) + 1, 0, ...args.ids);
        host.order = rest;
      }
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
const entry = (id: number) => field(id).closest<HTMLElement>(".entry")!;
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
  expect(
    container.querySelector(`[aria-label="Script (${TOTAL.toLocaleString("en")} rows)"]`),
  ).not.toBeNull();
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
  await settle(() => button("Undo").click());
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
    expect(entry(row).textContent).toContain("phone");
  }
  expect(entry(11).textContent).not.toContain("phone");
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
  await settle(() => type(labeled("Start"), "1.5"));
  await settle(() => enter(labeled("Start")));
  expect(times.get(14)).toEqual({ startMs: 1_500 });
  expect(labeled("Start").value).toBe("0:01.500");
  expect(button("Start of row 14").textContent).toBe("0:01.5");
  expect(new Set(renders)).toEqual(new Set([14]));

  await settle(() => type(labeled("End"), "1"));
  await settle(() => enter(labeled("End")));
  expect(entry(14).textContent).toContain("The end would come before the start");
  const discard = entry(14).querySelectorAll<HTMLElement>(".rejection button")[1]!;
  await settle(() => discard.click());
  expect(labeled("End").value).toBe("");
  expect(new Set(renders)).toEqual(new Set([14]));
});

test("what plugins say about the lines re-renders no row", async () => {
  await settle(() => field(20).focus());
  renders.length = 0;
  host.marks = "another mark";
  await settle(() => host.tell("content"));
  expect(entry(21).textContent).toContain("another mark");
  expect(renders).toEqual([]);
});

test("a proposal is taken from the line without rendering any row", async () => {
  await settle(() => field(22).focus());
  renders.length = 0;
  host.sent.length = 0;
  await settle(() => button("Proposals 1").click());
  expect(document.querySelector(".popover")!.textContent).toContain("shorter");
  await settle(() => button("Apply").click());
  expect(host.sent).toMatchObject([
    { view: { surface: "line-popover", row: 22 }, plugin: PLUGIN, action: "take" },
  ]);
  expect(renders).toEqual([]);
});

test("what a check finds re-renders only its row, and marks it", async () => {
  await settle(() => field(22).focus());
  renders.length = 0;
  const note = { id: 1, plugin: PLUGIN, category: "Typos", message: "Misspelled word" };
  host.notes.set(24, [{ ...note, start: 0, end: 4, replacement: "Line" }]);
  host.review = { issues: 0, suggestions: 1, checks: [] };
  await settle(() => host.tell("content"));
  expect(renders).toEqual([24]);
  expect(entry(24).querySelector(".noted .suggestion")!.textContent).toBe("line");
  expect(entry(24).querySelector(".note-card")).toBeNull();
  await settle(() => field(24).focus());
  expect(entry(24).querySelector(".note-card")!.textContent).toContain("Line 24Misspelled word");
  host.notes.clear();
  host.review = { issues: 0, suggestions: 0, checks: [] };
  await settle(() => host.tell("content"));
  expect(entry(24).querySelector(".noted, .note-card")).toBeNull();
  await settle(() => field(22).focus());
});

test("a time at the left of a line opens the field that changes it", async () => {
  await act(async () => {
    button("Start of row 16").click();
    await new Promise((resolve) => setTimeout(resolve, 40));
  });
  expect(new Set(renders)).toEqual(new Set([16, 22]));
  expect(entry(16).contains(document.activeElement)).toBe(true);
  expect(document.activeElement).toBe(labeled("Start"));
});

const pressAndWait = (label: string) =>
  act(async () => {
    button(label).click();
    await new Promise((resolve) => setTimeout(resolve, 40));
  });

test("a line goes between two rows, and before the first one, without rendering another", async () => {
  await settle(() => field(8).focus());
  renders.length = 0;
  await pressAndWait("Insert a line below row 5");
  expect(entry(5).nextElementSibling!.contains(labeled("Next line"))).toBe(true);
  expect(document.activeElement).toBe(labeled("Next line"));
  await pressAndWait("Insert a line at the start");
  const form = labeled("Next line").closest(".entry")!;
  expect(form.nextElementSibling).toBe(entry(1));
  expect(form.parentElement!.style.transform).toBe("translateY(0px)");
  host.sent.length = 0;
  await settle(() => type(labeled("Next line"), "first"));
  await settle(() => enter(labeled("Next line")));
  expect(host.sent).toMatchObject([{ after: 0, kind: "line", texts: ["first"] }]);
  expect(new Set(renders)).toEqual(new Set([8]));
});

test("marking rows, writing the next one and moving the panels re-render no row", async () => {
  await settle(() => button("Pick row 2").click());
  await settle(() =>
    button("Pick row 5").dispatchEvent(new MouseEvent("click", { bubbles: true, shiftKey: true })),
  );
  expect(container.querySelector("[role=toolbar]")!.textContent).toContain("4 lines");
  await settle(() => button("Clear selection").click());
  await writeAfter(8);
  renders.length = 0;
  await settle(() => type(labeled("Next line"), "next"));
  await settle(() => type(labeled("Next line"), ""));
  for (const label of [
    "Inspector",
    "Inspector",
    "Close bottom panel",
    "Open bottom panel",
    "Sidebar",
    "Sidebar",
  ]) {
    await settle(() => button(label).click());
  }
  await settle(() => button("Script settings").click());
  expect(document.querySelector("[role=dialog]")).not.toBeNull();
  await settle(() => button("Close").click());
  expect(renders).toEqual([]);
});

test("a line that the Host refuses comes back to where it was written", async () => {
  const gate = Promise.withResolvers<void>();
  host.insertGate = gate.promise;
  await settle(() => type(labeled("Next line"), "lost?"));
  await settle(() => enter(labeled("Next line")));
  expect(labeled("Next line").value).toBe("");
  await settle(() => gate.reject("full"));
  expect(labeled("Next line").value).toBe("lost?");
  expect(document.querySelector(".toaster")!.textContent).toContain("full");
  host.insertGate = Promise.resolve();
});

const undo = (target: HTMLElement) => {
  const event = new KeyboardEvent("keydown", {
    key: "z",
    ctrlKey: true,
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
  await settle(() => expect(undo(labeled("Next line"))).toBe(false));
});

const shown = () => container.querySelector<HTMLElement>(".inspector .panels");

test("the panel stays while a row outside the window is loaded", async () => {
  await settle(() => field(9).focus());
  await settle(() => button("Find and replace").click());
  await settle(() => type(labeled("Find"), "far"));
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
  expect(field(8).closest(".entry")!.nextElementSibling!.contains(labeled("Next line"))).toBe(true);
  await settle(() => type(labeled("Next line"), "between"));
  host.sent.length = 0;
  await settle(() => enter(labeled("Next line")));
  expect(host.sent).toMatchObject([{ after: 8, kind: "line", texts: ["between"] }]);
  await settle(() =>
    labeled("Next line").dispatchEvent(
      new KeyboardEvent("keydown", { key: "Escape", bubbles: true }),
    ),
  );
  expect(labeled("Next line")).toBeNull();
  expect(new Set(renders)).toEqual(new Set([4, 8]));
});

test("lines that are written quickly below a line keep their order", async () => {
  await writeAfter(8);
  host.sent.length = 0;
  const gate = Promise.withResolvers<void>();
  host.insertGate = gate.promise;
  for (const line of ["one", "two"]) {
    await settle(() => type(labeled("Next line"), line));
    await settle(() => enter(labeled("Next line")));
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
  await settle(() => button("Pick row 2").click());
  await settle(() => button("Delete").click());
  expect(container.querySelector("[role=toolbar]")!.textContent).toContain("1 line");
  expect(document.querySelector(".toaster")!.textContent).toContain("refused");
  await settle(() => button("Clear selection").click());
});

const point = (name: string, y: number) =>
  Object.assign(new MouseEvent(name, { bubbles: true, clientY: y }), { pointerType: "mouse" });

// jsdom lays nothing out, so each row says where it would be.
function layOut() {
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
    const all = [...container.querySelectorAll("[data-row]")];
    const at = this.matches("[data-row]") ? all.indexOf(this) : 0;
    const height = this.matches("[data-row]") ? 50 : 100 * 50;
    return DOMRect.fromRect({ y: at * 50, height });
  });
  return (id: number) => shownIds().indexOf(id) * 50;
}

const shownIds = () =>
  [...container.querySelectorAll<HTMLElement>("[data-row]")].map((row) => Number(row.dataset.row));

test("dragging one of 50,000 rows renders that row alone, wherever it lands", async () => {
  const top = layOut();
  host.sent.length = 0;
  renders.length = 0;
  const handle = button("Pick row 40");
  await settle(() => handle.dispatchEvent(point("pointerdown", top(40) + 25)));
  for (const y of [top(30), top(20), top(12) + 45]) {
    await settle(() => window.dispatchEvent(point("pointermove", y)));
  }
  expect(entry(40).className).toContain("moving");
  expect(container.querySelector<HTMLElement>(".drop")!.style.top).toBe(`${top(13)}px`);
  await settle(() => window.dispatchEvent(point("pointerup", top(12) + 45)));
  expect(host.sent).toMatchObject([{ ids: [40], after: 12 }]);
  expect(shownIds().slice(11, 14)).toEqual([12, 40, 13]);
  expect(container.querySelector(".drop, .moving")).toBeNull();
  // Once as it fades, and once as it is there again.
  expect(renders).toEqual([40, 40]);
});

test("the picked rows are dragged together, and Escape or the same place moves none", async () => {
  const top = layOut();
  await settle(() => button("Pick row 60").click());
  await settle(() => button("Pick row 62").click());
  host.sent.length = 0;
  const drag = async (y: number) => {
    await settle(() => button("Pick row 62").dispatchEvent(point("pointerdown", top(62) + 25)));
    await settle(() => window.dispatchEvent(point("pointermove", y)));
  };
  await drag(top(50));
  await settle(() =>
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true })),
  );
  await settle(() => window.dispatchEvent(point("pointerup", top(50))));
  expect(host.sent).toEqual([]);

  await settle(() => button("Pick row 60").click());
  await settle(() => button("Pick row 62").click());
  await settle(() => button("Pick row 60").click());
  await settle(() => button("Pick row 62").click());
  renders.length = 0;
  await drag(top(50) + 5);
  await settle(() => window.dispatchEvent(point("pointerup", top(50) + 5)));
  expect(host.sent).toMatchObject([{ ids: [60, 62], after: 49 }]);
  expect(new Set(renders)).toEqual(new Set([60, 62]));
  await settle(() => button("Clear selection").click());

  host.sent.length = 0;
  await drag(top(62) + 45);
  expect(container.querySelector(".drop")).toBeNull();
  await settle(() => window.dispatchEvent(point("pointerup", top(62) + 45)));
  expect(host.sent).toEqual([]);
});

test("a row that somebody else moves here from far away renders no other row", async () => {
  renders.length = 0;
  host.order = host.order.filter((id) => id !== 45_000);
  host.order.splice(5, 0, 45_000);
  await settle(() => host.tell("content"));
  expect(shownIds()[5]).toBe(45_000);
  expect(renders).toEqual([45_000]);
});

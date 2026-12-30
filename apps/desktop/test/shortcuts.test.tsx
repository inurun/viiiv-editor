// @vitest-environment jsdom
import { act } from "react";
import { createRoot } from "react-dom/client";
import { beforeAll, expect, test, vi } from "vitest";

import { App } from "../src/App";
import { invoke } from "../src/devHost";

const asked = vi.hoisted((): { command: string; args?: Record<string, unknown> }[] => []);
// How often each of these is still let through.
const refused = vi.hoisted(() => new Map<string, number>());
// What these wait for.
const held = vi.hoisted(() => new Map<string, Promise<void>>());
vi.mock("../src/devHost", async (load) => {
  const host = await load<typeof import("../src/devHost")>();
  return {
    ...host,
    async invoke(command: string, args?: Record<string, unknown>) {
      asked.push({ command, args });
      await held.get(command);
      const left = refused.get(command);
      if (left === 0) return Promise.reject("refused");
      if (left !== undefined) refused.set(command, left - 1);
      return host.invoke(command, args);
    },
  };
});

const container = document.body.appendChild(document.createElement("div"));
const setValue = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!;
const wait = () => act(() => new Promise((resolve) => setTimeout(resolve, 40)));

const found = (label: string, within: ParentNode = document) =>
  [...within.querySelectorAll<HTMLElement>("button, input, li, [role=tab], [role=menuitem]")].find(
    (it) => it.ariaLabel === label || it.textContent === label,
  );
async function press(label: string, within?: ParentNode) {
  const target = found(label, within);
  if (!target) throw new Error(`no ${label}`);
  await act(async () => target.click());
  await wait();
}
async function until(isDone: () => boolean) {
  for (let tries = 0; !isDone() && tries < 50; tries++) await wait();
}
const row = (id: number) => container.querySelector<HTMLInputElement>(`[aria-label="row ${id}"]`)!;
const lines = () =>
  [...container.querySelectorAll<HTMLInputElement>("[data-row] > .text > input")].map(
    ({ value }) => value,
  );
const type = (input: HTMLInputElement, value: string) =>
  act(async () => {
    setValue.call(input, value);
    input.dispatchEvent(new Event("input", { bubbles: true }));
  });
// Tells whether the keys did something.
async function keys(key: string, init: KeyboardEventInit = {}, target: Element = document.body) {
  const event = new KeyboardEvent("keydown", {
    key,
    ctrlKey: true,
    bubbles: true,
    cancelable: true,
    ...init,
  });
  await act(async () => target.dispatchEvent(event));
  await wait();
  return event.defaultPrevented;
}
const dialog = () => document.querySelector<HTMLElement>("[role=dialog]:not(.toast)");
const notices = () => document.querySelector(".toaster")?.textContent ?? "";
const setting = (label: string) => container.querySelector(`.keybindings [aria-label="${label}"]`)!;
const listed = () => [...container.querySelectorAll(".keybindings li")].map((it) => it.ariaLabel);
async function openKeybindings() {
  await keys(",");
  await press("Keybindings");
}

beforeAll(async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  HTMLCanvasElement.prototype.getContext = () => null;
  await act(async () => createRoot(container).render(<App />));
  await act(() => vi.waitFor(() => expect(lines()).toHaveLength(4)));
});

test("rows are added, moved and taken back from the keyboard", async () => {
  const before = lines();
  await act(async () => row(2).focus());
  expect(await keys("ArrowDown", { ctrlKey: false, altKey: true }, row(2))).toBe(true);
  expect(lines()).toEqual([before[0], before[2], before[1], before[3]]);
  expect(await keys("z", {}, row(2))).toBe(true);
  expect(lines()).toEqual(before);
  await keys("Enter", { shiftKey: true }, row(2));
  // The form for a new line stands above the row now.
  const entries = [...container.querySelectorAll(".entry")];
  expect(entries.findIndex((it) => it.matches(".draft"))).toBe(1);
});

test("lines stay where they are while a person writes elsewhere", async () => {
  const before = lines();
  const move = { ctrlKey: false, altKey: true };
  await press("Pick row 2");
  await press("Find and replace");
  const search = found("Find")! as HTMLInputElement;
  for (const key of ["ArrowDown", "ArrowUp"]) expect(await keys(key, move, search)).toBe(false);
  expect(await keys("d", {}, search)).toBe(false);
  expect(lines()).toEqual(before);
  await press("Close find");
  await press("Clear selection");
});

test("nothing runs while text is composed, a dialog or a menu is open", async () => {
  const before = lines();
  await act(async () => row(2).focus());
  expect(await keys("d", { isComposing: true }, row(2))).toBe(false);
  expect(await keys("d", { keyCode: 229 }, row(2))).toBe(false);
  // It would only move the caret or type there.
  expect(await keys("Backspace", { ctrlKey: false }, row(2))).toBe(false);

  await press("Script settings");
  expect(await keys("d", {}, row(2))).toBe(false);
  await press("Close", document.querySelector("[role=dialog]")!);
  await press("New script");
  expect(document.querySelector("[role=menu]")).not.toBeNull();
  expect(await keys("b")).toBe(false);
  await act(async () => document.querySelector<HTMLElement>("[role=menuitem]")!.focus());
  await keys("Escape", { ctrlKey: false }, document.querySelector("[role=menu]")!);
  expect(document.querySelector("[role=menu]")).toBeNull();
  expect(lines()).toEqual(before);
  expect(await keys("b")).toBe(true);
  expect(container.querySelector("nav")).toBeNull();
  await keys("b");
});

async function paste(text: string) {
  const event = new Event("paste", { bubbles: true, cancelable: true });
  Object.assign(event, { clipboardData: { getData: () => text } });
  await act(async () => found("Next line")!.dispatchEvent(event));
}

test("what is pasted while other lines are still added stays whole", async () => {
  const before = lines();
  const waiting: (() => void)[] = [];
  held.set("insert_rows", new Promise((resolve) => void waiting.push(resolve)));
  await paste("一\n二");
  await press("Add 2", dialog()!);
  await press("Cancel", dialog()!);
  await until(() => dialog() === null);
  await paste("三\n四\n五");
  held.clear();
  waiting[0]!();
  await until(() => lines().length === before.length + 2);
  await wait();
  expect(found("Add 3", dialog()!)).toBeDefined();
  await press("Cancel", dialog()!);
  await until(() => dialog() === null);
  await keys("z");
  expect(lines()).toEqual(before);
});

test("lines that are pasted again after a failure are not there twice", async () => {
  const before = lines();
  await paste("Speaker A: 一\n# 二\nSpeaker A: 三\n先生: 四");
  await act(() => vi.waitFor(() => expect(dialog()!.querySelector(".names")).not.toBeNull()));
  refused.set("insert_rows", 1);
  refused.set("plugin_slots", 0);
  await press("Add 4", dialog()!);
  await until(() => found("Add 3", dialog()!) !== undefined);
  refused.clear();
  expect(lines()).toHaveLength(before.length + 1);
  expect(notices()).toContain("1 line has no speaker yet");
  expect(dialog()!.querySelector("[role=alert]")!.textContent).toContain("refused");
  asked.length = 0;
  await press("Add 3", dialog()!);
  await until(() => dialog() === null);
  const added = lines().filter((line) => !before.includes(line));
  expect(added.toSorted()).toEqual(["一", "三", "二", "四"]);
  expect(asked.filter(({ command }) => command === "plugin_slots")).toHaveLength(2);
  for (let step = 0; lines().length > before.length && step < 9; step++) await keys("z");
  expect(lines()).toEqual(before);
});

test("a shortcut of a plugin works on the text that is still being typed", async () => {
  const [, before] = lines();
  await act(async () => row(2).focus());
  await type(row(2), "typed just now");
  asked.length = 0;
  // Exporting needs no row, and the text is not sent by leaving the field.
  await keys("s", { shiftKey: true }, row(2));
  const done = asked.filter(({ command }) => ["set_text", "plugin_action"].includes(command));
  expect(done).toMatchObject([
    { command: "set_text", args: { id: 2, text: "typed just now" } },
    { command: "plugin_action", args: { action: "export" } },
  ]);

  // Nothing is exported without what the person sees.
  refused.set("set_text", 0);
  await type(row(2), "typed too late");
  asked.length = 0;
  await keys("s", { shiftKey: true }, row(2));
  refused.clear();
  expect(asked.map(({ command }) => command)).not.toContain("plugin_action");
  expect(notices()).toContain("could not be saved");
  await type(row(2), before!);
  await act(async () => row(2).blur());
  await wait();
  expect(lines()[1]).toBe(before);
});

test("a shortcut of a plugin runs only while the plugin may", async () => {
  // The development Host cannot write the file, and says so.
  expect(await keys("s", { shiftKey: true })).toBe(true);
  expect(notices()).toContain("Export subtitles");
  expect(notices()).toContain("writes no files");
  // Held keys mean nothing else to the browser.
  expect(await keys("s", { shiftKey: true, repeat: true })).toBe(true);

  // It still waits for access.
  expect(await keys("a", { shiftKey: true })).toBe(false);
  const plugin = "viiiv.audio-export";
  await act(() => invoke("approve_plugin", { plugin, shown: ["read-voices"] }));
  await wait();
  expect(await keys("a", { shiftKey: true })).toBe(true);
  await act(() => invoke("enable_plugin", { plugin, isEnabled: false }));
  await wait();
  expect(await keys("a", { shiftKey: true })).toBe(false);
});

test("a plugin gets keys of the app only if a person gives them to it", async () => {
  await act(() => invoke("refresh_store"));
  const plugin = "com.example.everywhere";
  await act(() => invoke("install_plugin", { plugin, sha256: `${plugin}@0.1.0` }));
  await wait();
  await openKeybindings();
  expect(setting("Apply").textContent).toContain("Ctrl+Z is taken by Undo");

  await press("Change the keys of Apply: Ctrl+Z");
  const button = found("Press the keys for Apply")!;
  await keys("Shift", { ctrlKey: false, shiftKey: true }, button);
  await keys("v", {}, button);
  expect(setting("Apply").textContent).toContain("text fields use these keys");
  await keys("k", {}, button);
  expect(setting("Apply").textContent).toContain("Ctrl+K");
  expect(setting("Apply").textContent).not.toContain("taken");
  expect(await invoke("keybindings")).toEqual({ [`${plugin}.accept`]: "Mod+K" });

  await press("Back");
  await act(async () => row(2).focus());
  await act(() => vi.waitFor(() => expect(found("Apply", container)).toBeDefined()));
  expect(await keys("k", {}, row(2))).toBe(true);
  await act(() => vi.waitFor(() => expect(found("Applied", container)).toBeDefined()));
});

test("keys are searched, taken away and reset", async () => {
  await openKeybindings();
  const search = found("Search commands") as HTMLInputElement;
  for (const [query, expected] of [
    ["ctrl+shift+z", ["Redo"]],
    ["duplic", ["Duplicate"]],
    ["subtitles", ["Export subtitles"]],
    ["nothing at all", []],
  ] as const) {
    await type(search, query);
    expect(listed(), query).toEqual(expected);
  }
  await type(search, "");

  const undo = () => setting("Undo").textContent;
  await press("Change the keys of Undo: Ctrl+Z");
  await keys("Escape", { ctrlKey: false }, found("Press the keys for Undo")!);
  expect(undo()).toContain("Ctrl+Z");
  await press("Change the keys of Undo: Ctrl+Z");
  await keys("f", {}, found("Press the keys for Undo")!);
  expect(undo()).toContain("Ctrl+F is also set for Find and replace");
  expect(setting("Find and replace").textContent).toContain("Ctrl+F is taken by Undo");
  await press("Clear the keys of Undo");
  expect(undo()).toContain("None");

  await press("Back");
  expect(await keys("z")).toBe(false);
  await openKeybindings();
  await press("Reset the keys of Undo");
  expect(undo()).toContain("Ctrl+Z");
  await press("Clear the keys of Redo");
  await press("Reset all");
  await press("Reset all", document.querySelector("[role=alertdialog]")!);
  expect(await invoke("keybindings")).toEqual({});
  expect(setting("Redo").textContent).toContain("Ctrl+Shift+Z");
});

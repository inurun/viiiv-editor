// @vitest-environment jsdom
import { expect, test, vi } from "vitest";

import { createDispatcher, type Run } from "../src/commands/dispatcher";

function harness(run: Run) {
  const dispatcher = createDispatcher();
  dispatcher.add(() => run);
  return (key: string, repeat = false, target: Element = document.body) => {
    const init = { key, ctrlKey: true, repeat, bubbles: true, cancelable: true };
    const event = new KeyboardEvent("keydown", init);
    target.addEventListener("keydown", (it) => dispatcher.press(it as KeyboardEvent), {
      once: true,
    });
    target.dispatchEvent(event);
    return event.defaultPrevented;
  };
}

test("held keys run a command once and never reach the browser", () => {
  const run = vi.fn<Run>();
  const press = harness(run);
  expect(press("f")).toBe(true);
  expect(press("f", true)).toBe(true);
  // What the command has opened may have the focus by now.
  const dialog = document.body.appendChild(document.createElement("div"));
  dialog.setAttribute("role", "dialog");
  expect(press("f", true, dialog)).toBe(true);
  expect(run).toHaveBeenCalledOnce();
  // Pressed again, they belong to the dialog.
  expect(press("f", false, dialog)).toBe(false);
  expect(press("f", true, dialog)).toBe(false);
  dialog.remove();
});

test("undo goes on while its keys are held", () => {
  const run = vi.fn<Run>();
  const press = harness(run);
  for (const isRepeat of [false, true, true]) expect(press("z", isRepeat)).toBe(true);
  expect(run).toHaveBeenCalledTimes(3);
});

test("keys that do nothing here are left alone, however long they are held", () => {
  const press = harness(() => false);
  for (const isRepeat of [false, true]) expect(press("f", isRepeat)).toBe(false);
});

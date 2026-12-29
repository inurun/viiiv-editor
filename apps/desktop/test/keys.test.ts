// @vitest-environment jsdom
import { expect, test } from "vitest";

import { belongToText, keysOf, showKeys } from "../src/keys";

const press = (init: KeyboardEventInit) => new KeyboardEvent("keydown", init);

test("the same command has the same keys on every system", () => {
  const z = { key: "z", code: "KeyZ" };
  expect(keysOf(press({ ...z, metaKey: true }), true)).toBe("Mod+Z");
  expect(keysOf(press({ ...z, ctrlKey: true }), false)).toBe("Mod+Z");
  expect(keysOf(press({ ...z, ctrlKey: true }), true)).toBe("Ctrl+Z");
  // The Windows key belongs to the system.
  expect(keysOf(press({ ...z, metaKey: true }), false)).toBeNull();
  expect(keysOf(press({ key: "Z", code: "KeyZ", metaKey: true, shiftKey: true }), true)).toBe(
    "Mod+Shift+Z",
  );
});

test("a modifier does not change the name of the key", () => {
  expect(keysOf(press({ key: "ß", code: "KeyS", altKey: true, metaKey: true }), true)).toBe(
    "Mod+Alt+S",
  );
  expect(keysOf(press({ key: "!", code: "Digit1", shiftKey: true }), true)).toBe("Shift+1");
  expect(keysOf(press({ key: "?", code: "Slash", shiftKey: true }), true)).toBe("Shift+/");
  expect(keysOf(press({ key: "я", code: "KeyZ", ctrlKey: true }), false)).toBe("Mod+Z");
  // Where a layout has other keys, a person sees what is written on them.
  expect(keysOf(press({ key: "@", code: "BracketLeft", metaKey: true }), true)).toBe("Mod+@");
  expect(keysOf(press({ key: "+", code: "Equal", metaKey: true }), true)).toBe("Mod+Plus");
  expect(keysOf(press({ key: " ", code: "Space", ctrlKey: true }), false)).toBe("Mod+Space");
});

test("what only types or composes text is no shortcut", () => {
  for (const key of ["Shift", "Meta", "Dead", "Process", "あ"]) {
    expect(keysOf(press({ key }), true), key).toBeNull();
  }
  const enter = { key: "Enter", metaKey: true };
  expect(keysOf(press({ ...enter, isComposing: true }), true)).toBeNull();
  expect(keysOf(press({ ...enter, keyCode: 229 }), true)).toBeNull();
  const euro = { key: "€", code: "KeyE", ctrlKey: true, altKey: true, modifierAltGraph: true };
  expect(keysOf(press(euro), false)).toBeNull();
});

test("keys are shown as the system writes them", () => {
  expect(showKeys("Mod+Shift+Z", true)).toBe("⇧⌘Z");
  expect(showKeys("Mod+Shift+Z", false)).toBe("Ctrl+Shift+Z");
  expect(showKeys("Alt+ArrowUp", true)).toBe("⌥↑");
  expect(showKeys("Backspace", false)).toBe("Backspace");
  expect(showKeys("Mod+Plus", false)).toBe("Ctrl++");
});

test("a text field keeps the keys that type or move in it", () => {
  const typing = ["Backspace", "Escape", "S", "Shift+S", "Alt+S", "Alt+Space"];
  const editing = [
    "Mod+ArrowLeft",
    "Mod+Shift+ArrowUp",
    "Ctrl+ArrowRight",
    "Mod+Backspace",
    "Ctrl+Delete",
    "Mod+Home",
    "Mod+Shift+End",
    "Alt+Backspace",
    "Alt+ArrowLeft",
  ];
  for (const keys of [...typing, ...editing]) {
    expect(belongToText(keys), keys).toBe(true);
  }
  for (const keys of ["Mod+S", "Ctrl+S", "F5", "Alt+ArrowUp", "Mod+Enter"]) {
    expect(belongToText(keys), keys).toBe(false);
  }
});

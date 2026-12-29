import type { KeyboardEvent as ReactKeyboardEvent } from "react";

// WebKit reports the Enter that ends an IME composition only as keyCode 229.
const isPartOfComposition = ({ isComposing: is, keyCode }: KeyboardEvent) => is || keyCode === 229;

export const isComposing = ({ nativeEvent }: ReactKeyboardEvent) =>
  isPartOfComposition(nativeEvent);

export const IS_MAC = /mac/i.test(navigator.platform);

// How macOS writes them, in its order.
const MODIFIERS = { Ctrl: "⌃", Alt: "⌥", Shift: "⇧", Mod: "⌘" };
const NAMES: Record<string, [mac: string, other: string]> = {
  ArrowDown: ["↓", "↓"],
  ArrowLeft: ["←", "←"],
  ArrowRight: ["→", "→"],
  ArrowUp: ["↑", "↑"],
  Backspace: ["⌫", "Backspace"],
  Delete: ["⌦", "Delete"],
  End: ["↘", "End"],
  Enter: ["↩", "Enter"],
  Escape: ["Esc", "Esc"],
  Home: ["↖", "Home"],
  Insert: ["Insert", "Insert"],
  PageDown: ["⇟", "Page Down"],
  PageUp: ["⇞", "Page Up"],
  Plus: ["+", "+"],
  Space: ["Space", "Space"],
  Tab: ["⇥", "Tab"],
};
// What a key types without a modifier on most keyboards, for where Shift or Option changes it.
const CODES: Record<string, string> = {
  Backquote: "`",
  Backslash: "\\",
  BracketLeft: "[",
  BracketRight: "]",
  Comma: ",",
  Equal: "=",
  Minus: "-",
  Period: ".",
  Quote: "'",
  Semicolon: ";",
  Slash: "/",
};
const FUNCTION_KEY = /^F([1-9]|1[0-2])$/;

function nameOf({ key, code, shiftKey, altKey }: KeyboardEvent) {
  if (key === " " || code === "Space") return "Space";
  if (key in NAMES || FUNCTION_KEY.test(key)) return key;
  if (/^[a-z]$/i.test(key)) return key.toUpperCase();
  const digit = /^Digit(\d)$/.exec(code)?.[1];
  if (digit !== undefined) return digit;
  // Option types other letters, and so do other alphabets.
  const letter = /^Key([A-Z])$/.exec(code)?.[1];
  if (letter !== undefined) return letter;
  const plain = shiftKey || altKey ? (CODES[code] ?? key) : key;
  if (plain === "+") return "Plus";
  return /^[!-~]$/.test(plain) ? plain : null;
}

// The keys in the form that the Host keeps, such as `Mod+Shift+Z`. Null while they are not complete.
export function keysOf(event: KeyboardEvent, isMac = IS_MAC) {
  const { metaKey, ctrlKey, altKey, shiftKey } = event;
  // AltGr types characters, though Windows tells it as Ctrl and Alt.
  if (isPartOfComposition(event) || event.getModifierState("AltGraph")) return null;
  if (!isMac && metaKey) return null;
  const name = nameOf(event);
  if (name === null) return null;
  const modifiers = [
    (isMac ? metaKey : ctrlKey) && "Mod",
    isMac && ctrlKey && "Ctrl",
    altKey && "Alt",
    shiftKey && "Shift",
  ];
  return [...modifiers.filter((it) => it !== false), name].join("+");
}

const split = (keys: string) => {
  const modifiers = keys.split("+");
  return { name: modifiers.pop()!, modifiers };
};

export function showKeys(keys: string, isMac = IS_MAC) {
  const { name, modifiers } = split(keys);
  const shown = NAMES[name]?.[isMac ? 0 : 1] ?? name;
  if (!isMac) return [...modifiers.map((it) => (it === "Mod" ? "Ctrl" : it)), shown].join("+");
  const symbols = Object.entries(MODIFIERS).filter(([modifier]) => modifiers.includes(modifier));
  return `${symbols.map(([, symbol]) => symbol).join("")}${shown}`;
}

// With any modifier they move in a text or change it.
const EDITING = /^(Arrow(Down|Left|Right|Up)|Backspace|Delete|End|Home)$/;

// Whether a text field needs these keys itself.
export function belongToText(keys: string) {
  const { name, modifiers } = split(keys);
  // A field of one line has Home and End for what these do.
  const movesLines = /^Alt\+(Shift\+)?Arrow(Down|Up)$/.test(keys);
  if (EDITING.test(name)) return !movesLines;
  if (modifiers.includes("Mod") || modifiers.includes("Ctrl") || FUNCTION_KEY.test(name)) {
    return false;
  }
  return !modifiers.includes("Alt") || !(name in NAMES) || name === "Space" || name === "Plus";
}

export const isBare = (keys: string) => {
  const { name, modifiers } = split(keys);
  return !FUNCTION_KEY.test(name) && !modifiers.some((it) => it !== "Shift");
};

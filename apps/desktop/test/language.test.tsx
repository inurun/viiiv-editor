// @vitest-environment jsdom
import { setLanguage } from "@viiiv/i18n";
import { act } from "react";
import { createRoot } from "react-dom/client";
import { afterEach, beforeAll, expect, test, vi } from "vitest";

import { App } from "../src/App";
import "../src/devHost";
import { chooseLanguage, startLanguage } from "../src/language";

const container = document.body.appendChild(document.createElement("div"));
let preferred = ["en-US"];

const shows = (text: string) =>
  act(() => vi.waitFor(() => expect(document.body.textContent).toContain(text), 3_000));
const press = (label: string) =>
  act(async () => {
    const all = [...document.querySelectorAll<HTMLElement>("button, [role=tab]")];
    const found = all.find((it) => it.textContent === label);
    if (!found) throw new Error(`no ${label}`);
    found.click();
  });
const lang = () => document.documentElement.lang;
const changeSystem = (next: string[]) =>
  act(async () => {
    preferred = next;
    dispatchEvent(new Event("languagechange"));
  });

beforeAll(async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  vi.spyOn(navigator, "languages", "get").mockImplementation(() => preferred);
  HTMLCanvasElement.prototype.getContext = () => null;
  startLanguage();
  await act(async () => createRoot(container).render(<App />));
  await shows("Settings");
});

afterEach(() => act(async () => chooseLanguage("system")));

test("the whole window changes as soon as another language is chosen", async () => {
  expect(lang()).toBe("en");
  await press("Settings");
  await press("Language");
  await press("日本語");
  expect(lang()).toBe("ja");
  expect(localStorage.getItem("language")).toBe("ja");
  // The app, what its commands are called, and what the plugins send.
  await press("キー割り当て");
  await shows("元に戻す");
  await shows("字幕を書き出す");
  await shows("音声の書き出し");
  expect(document.body.textContent).not.toMatch(/Undo|Export subtitles|Audio Export/);
  await press("言語");
  await press("English");
  await press("Keybindings");
  await shows("Export subtitles");
  expect(lang()).toBe("en");
});

test("the language of the system counts until one is chosen, and English where it is unknown", async () => {
  await changeSystem(["ja-JP", "en-US"]);
  expect(lang()).toBe("ja");
  await changeSystem(["fr-FR"]);
  expect(lang()).toBe("en");
  await act(async () => chooseLanguage("ja"));
  await changeSystem(["en-US"]);
  expect(lang()).toBe("ja");
});

test("another window of this PC follows, and a new one starts with what was chosen", async () => {
  await act(async () => {
    localStorage.setItem("language", "ja");
    dispatchEvent(new StorageEvent("storage", { key: "language", newValue: "ja" }));
  });
  expect(lang()).toBe("ja");
  await act(async () => setLanguage("en"));
  await act(async () => startLanguage());
  expect(lang()).toBe("ja");
  // Whatever else may stand there means that nothing was chosen.
  localStorage.setItem("language", "xx");
  await act(async () => startLanguage());
  expect(lang()).toBe("en");
});

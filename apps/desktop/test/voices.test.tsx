// @vitest-environment jsdom
import { act } from "react";
import { createRoot } from "react-dom/client";
import { beforeAll, expect, test, vi } from "vitest";

import { App } from "../src/App";
import { invoke } from "../src/devHost";

const VOICEVOX = "viiiv.voicevox";
const EXPORT = "viiiv.audio-export";
const script = "default";

const container = document.body.appendChild(document.createElement("div"));
const heard: EventTarget[] = [];

class FakeAudio extends EventTarget {
  currentTime = 0;
  play() {
    heard.push(this);
    return Promise.resolve();
  }
  pause() {
    heard.splice(heard.indexOf(this), 1);
  }
}

const wait = (ms = 40) => act(() => new Promise((resolve) => setTimeout(resolve, ms)));
async function until(isDone: () => boolean) {
  for (let tries = 0; !isDone(); tries++) {
    if (tries > 80) throw new Error(document.body.textContent);
    await wait();
  }
}
const labels = "button, [role=menuitem]";
const found = (label: string, within: ParentNode = document) =>
  [...within.querySelectorAll<HTMLElement>(labels)].find(
    (it) => it.ariaLabel?.replace(" (your changes)", "") === label || it.textContent === label,
  );
async function press(label: string, within?: ParentNode) {
  await until(() => found(label, within) !== undefined);
  await act(async () => found(label, within)!.click());
  await wait();
}
const bar = () => container.querySelector(".playback")!;
const entry = (id: number) => container.querySelector(`[data-row="${id}"]`)!;
const heardRows = () =>
  [...container.querySelectorAll<HTMLElement>(".entry.heard")].map((it) => Number(it.dataset.row));
const notices = () => document.querySelector(".toaster")!.textContent;
const position = () => container.querySelector<HTMLInputElement>('[aria-label="Position"]')!;
const setValue = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!;

beforeAll(async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  vi.stubGlobal("Audio", FakeAudio);
  URL.createObjectURL = () => "blob:";
  URL.revokeObjectURL = () => {};
  HTMLCanvasElement.prototype.getContext = () => null;
  await invoke("refresh_store");
  await invoke("install_plugin", { plugin: VOICEVOX, sha256: `${VOICEVOX}@0.1.0` });
  const store = (await invoke("store")) as { plugins: { id: string; pending: unknown[] }[] };
  for (const plugin of [VOICEVOX, EXPORT]) {
    const { pending } = store.plugins.find(({ id }) => id === plugin)!;
    await invoke("approve_plugin", { plugin, shown: pending });
  }
  const cast = [{ id: "Narrator", name: "Narrator", voices: { [VOICEVOX]: "1" } }];
  const added = cast.map((it) => JSON.stringify(it));
  const picker = { surface: "speaker-picker", row: null };
  const plugin = "viiiv.plain-speaker";
  await act(async () => {
    await invoke("plugin_slot", { script, view: picker, plugin, slot: "add", value: added });
    const value = ["Narrator"];
    const rows = [2, 3, 4];
    const slot = { surface: "line-form", plugin, slot: "speaker", rows, value };
    await invoke("plugin_slots", { script, ...slot });
    await invoke("set_text", { script, id: 4, text: "Oh no!!" });
  });
  await act(async () => createRoot(container).render(<App />));
  await until(() => container.querySelectorAll("[data-row]").length === 4);
});

test("missing voices are made together, and the one that fails is shown", async () => {
  expect(entry(2).classList).not.toContain("heard");
  await press("Update 3 voices");
  expect(bar().textContent).toContain("0/3");
  expect(entry(2).querySelector(".spinner")).not.toBeNull();
  await until(() => bar().textContent!.includes("1 voice failed"));
  expect(bar().textContent).toContain("Retry");
  expect(found("Failed", entry(4))!.title).toContain("Can’t connect");
  await press("1 voice failed");
  expect(entry(4).classList).toContain("selected");
  await act(() => invoke("set_text", { script, id: 4, text: "Oh yes" }));
  await press("Undo");
  await press("Redo");
});

test("the Script is heard line by line, also from a chosen one", async () => {
  await press("Play", bar());
  await until(() => heard.length === 1);
  expect(heardRows()).toEqual([2]);
  await act(async () => void heard[0]!.dispatchEvent(new Event("ended")));
  await until(() => heard.length === 1 && heardRows()[0] === 3);
  await until(() => container.querySelector(".stack.heard")?.textContent?.includes("day") === true);

  // Moving the Timeline moves the playback.
  await act(async () => {
    setValue.call(position(), "100");
    position().dispatchEvent(new Event("input", { bubbles: true }));
  });
  expect(heard).toHaveLength(0);
  await act(async () => void position().dispatchEvent(new Event("focusout", { bubbles: true })));
  await until(() => heardRows()[0] === 2);
  await press("Pause", bar());
  expect(heard).toHaveLength(0);
  await press("Stop", bar());
  await until(() => position().value === "0");

  await act(async () =>
    entry(3).dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true })),
  );
  await press("Play from hereCtrl+Alt+P");
  await until(() => heardRows()[0] === 3);
  await press("Stop", bar());
  expect(heardRows()).toEqual([]);
});

test("an export shows how far it is and how it ended", async () => {
  await press("Export");
  const status = () => container.querySelector(".export")?.textContent ?? "";
  await press("Export WAV");
  await until(() => /Exporting [1-9]\d%/.test(status()));
  expect(container.querySelector(".modes")!.textContent).toMatch(/Export [1-9]\d%/);
  await until(() => status().includes("Stopped"));
  expect(status()).toContain("Lines 3/4");
  await press("Script");
  await press("Retry", bar());
  await until(() => !bar().textContent!.includes("voice"));
  await press("Export");
  await press("Retry");
  await press("Script");
  await until(() => notices()!.includes("Export finished"));
  await press("Export");
  await until(() => found("Show folder") !== undefined);
  expect(status()).toContain("Today");
});

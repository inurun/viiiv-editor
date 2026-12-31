// @vitest-environment jsdom
import type { Surface } from "@viiiv/client";
import { wordsOf } from "@viiiv/i18n";
import { act } from "react";
import { createRoot } from "react-dom/client";
import { beforeAll, expect, test, vi } from "vitest";

import { App } from "../src/App";
// Loaded on the first request otherwise, which takes too long on a busy machine.
import "../src/devHost";
import { scriptIpc } from "../src/ipc";

const SURFACES = wordsOf("en").surfaces;
const container = document.body.appendChild(document.createElement("div"));
const setValue = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!;

const shows = (text: string) =>
  act(() => vi.waitFor(() => expect(document.body.textContent).toContain(text), 3_000));
const find = (role: string, label: string, within: ParentNode = document) =>
  [...within.querySelectorAll<HTMLElement>(role)].find(
    (found) => found.textContent === label || found.ariaLabel === label,
  );

async function press(label: string, within?: ParentNode, role = "button") {
  const found = find(role, label, within);
  if (!found) throw new Error(`no ${role} ${label}`);
  await act(async () => {
    found.click();
    await new Promise((resolve) => setTimeout(resolve, 20));
  });
}
const type = (input: HTMLInputElement, value: string) =>
  act(async () => {
    setValue.call(input, value);
    input.dispatchEvent(new Event("input", { bubbles: true }));
  });
const enter = (input: HTMLInputElement) =>
  act(async () => {
    input.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    await new Promise((resolve) => setTimeout(resolve, 20));
  });
const submit = (input: HTMLInputElement) => act(async () => input.form!.requestSubmit());
const dialog = () => document.querySelector<HTMLElement>("[role=dialog]")!;
const close = () => press("Close", dialog());
const field = (label: string) =>
  document.querySelector<HTMLInputElement>(`input[aria-label="${label}"]`)!;
const rows = () => container.querySelector<HTMLElement>(".rows")!;
const hasRows = (count: number) =>
  act(() =>
    vi.waitFor(
      () => expect(rows()?.ariaLabel).toBe(`Script (${count.toLocaleString("en")} rows)`),
      3_000,
    ),
  );
const lines = () =>
  [...container.querySelectorAll<HTMLInputElement>("[data-row] > .text > input")].map(
    ({ value }) => value,
  );

beforeAll(async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  HTMLCanvasElement.prototype.getContext = () => null;
  await act(async () => createRoot(container).render(<App />));
  await hasRows(4);
});

test("a plugin shows something at every one of the 14 surfaces", async () => {
  await press("Default Project");
  await press("Store");
  await shows("Everywhere example");
  await press("Install", find("article", "com.example.everywhere"));
  const seen = new Set<Surface>();
  async function sees(surface: Surface) {
    await shows(`Example: ${SURFACES[surface]}`);
    seen.add(surface);
  }

  // Only one letter of a name fits where the speakers are.
  async function seesShort(surface: Surface, place: string) {
    const name = `${place} [aria-label="Example: ${SURFACES[surface]}"]`;
    await act(() => vi.waitFor(() => expect(document.querySelector(name)).not.toBeNull()));
    seen.add(surface);
  }

  await press("Plugins2");
  await shows("Everywhere example");
  const row = find("li", "com.example.everywhere")!;
  await act(async () => row.querySelector<HTMLElement>("button")!.click());
  await sees("plugin-page");

  await press("Scripts");
  await press("default");
  await seesShort("line-row", ".avatar");
  await act(async () => field("row 3").focus());
  await seesShort("line-form", ".speakers");
  await sees("inspector");
  await press("Proposals 1");
  await sees("line-popover");
  await press("Fine-tune");
  await sees("drawer");
  await close();
  await sees("bottom-panel");
  await sees("timeline-track");
  await press("Issues", undefined, "[role=tab]");
  await sees("review-panel");
  await press("Timeline", undefined, "[role=tab]");
  await press("Script settings");
  await sees("speaker-picker");
  await press("Everywhere example", dialog(), "[role=tab]");
  await sees("settings-page");
  await press("Dialog", dialog(), "[role=tab]");
  await sees("modal");
  await close();
  await press("Export");
  await press("Everywhere exampleA test Plugin");
  await sees("export-target");
  await press("Everywhere example");
  await sees("mode-view");
  await press("Script");
  expect(seen).toEqual(new Set(Object.keys(SURFACES)));
});

test("a new Script is named, set up and then written", async () => {
  await press("New script");
  await press("Empty", document, "[role=menuitem]");
  await type(dialog().querySelector("input")!, "第1話");
  await press("Create", dialog());
  await shows("Add speaker");
  await press("Add speaker", dialog());
  expect(dialog().querySelectorAll("input")).toHaveLength(5);
  await press("Create", dialog());
  expect(lines()).toEqual([]);

  for (const text of ["一", "二"]) {
    await type(field("Next line"), text);
    await enter(field("Next line"));
  }
  await press("Section");
  await type(field("Next line"), "おわり");
  await enter(field("Next line"));
  expect(lines()).toEqual(["一", "二", "おわり"]);
  expect(container.querySelectorAll(".entry.section")).toHaveLength(1);
});

async function paste(text = "三\n\n 四 \r\n") {
  const event = new Event("paste", { bubbles: true, cancelable: true });
  Object.assign(event, { clipboardData: { getData: () => text } });
  await act(async () => field("Next line").dispatchEvent(event));
}

test("several lines are pasted only after a look, and undone together", async () => {
  const before = lines();
  await paste();
  await press("Cancel", dialog());
  expect(lines()).toEqual(before);
  await paste();
  await press("Add 2", dialog());
  expect(lines()).toEqual([...before, "三", "四"]);
  await press("Undo");
  expect(lines()).toEqual(before);
});

test("pasted names get speakers, and a missing one is added", async () => {
  const before = lines();
  await paste("Speaker A: 五\n先生: 六\n先生「七」");
  await act(() => vi.waitFor(() => expect(dialog().querySelector(".names")).not.toBeNull()));
  expect(dialog().querySelector(".names")!.textContent).toContain("New speaker");
  await press("Add 3", dialog());
  await wait();
  expect(lines()).toEqual([...before, "五", "六", "七"]);
  const names = [...container.querySelectorAll(".entry.line .avatar [aria-label]")];
  const own = names.flatMap(({ ariaLabel }) => (/^(Pick|Ex)/.test(ariaLabel!) ? [] : [ariaLabel]));
  expect(own).toEqual(["Speaker A", "先生", "先生"]);
  for (let step = 0; step < 4; step++) await press("Undo");
  expect(lines()).toEqual(before);
});

test("the whole Script is changed as one text after a look, and undone at once", async () => {
  const before = lines();
  const area = () => dialog().querySelector("textarea")!;
  const write = (value: string) =>
    act(async () => {
      const { set } = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value")!;
      set!.call(area(), value);
      area().dispatchEvent(new Event("input", { bubbles: true }));
    });
  const isOff = (label: string) => (find("button", label, dialog()) as HTMLButtonElement).disabled;
  const isOpened = () => act(() => vi.waitFor(() => expect(area().readOnly).toBe(false)));

  await press("Edit as text");
  await isOpened();
  expect(area().value).toBe("一\n二\n\n# おわり");
  expect([isOff("Check changes"), isOff("Apply all")]).toEqual([false, true]);
  await press("Check changes", dialog());
  await shows("Nothing changes");
  expect([isOff("Check changes"), isOff("Apply all")]).toEqual([true, true]);

  await write("一\nNobody: 二");
  expect(dialog().textContent).not.toContain("Nothing changes");
  await press("Check changes", dialog());
  await shows("Nothing can be applied until these are fixed");
  expect(isOff("Apply all")).toBe(true);
  await press("Line 2", dialog());
  expect([area().selectionStart, area().selectionEnd]).toEqual([2, 11]);

  // Somebody else changes the Script meanwhile.
  await write("Speaker A: 一\n三\n\n# おわり");
  await scriptIpc("第1話").insertRows(null, "line", ["四"]);
  await press("Check changes", dialog());
  await shows("another device changed this first");
  await press("Compare with the Script as it is now", dialog());
  await shows("2 changed, 1 removed");
  await press("Cancel", dialog());
  await shows("Discard the changed text?");
  await press("Cancel", document.querySelector("[role=alertdialog]")!);
  await press("Apply all", dialog());
  await act(() => vi.waitFor(() => expect(dialog()).toBeNull()));
  expect(lines()).toEqual(["一", "三", "おわり"]);
  await press("Undo");
  expect(lines()).toEqual([...before, "四"]);
  await press("Undo");
  expect(lines()).toEqual(before);

  await press("Edit as text");
  await isOpened();
  await press("Cancel", dialog());
  expect(dialog()).toBeNull();

  // The dialog of one Script does not open again in another one or later.
  await press("Edit as text");
  await isOpened();
  for (const script of ["default", "第1話"]) {
    await press(script);
    await hasRows(script === "default" ? 4 : 3);
    expect(dialog()).toBeNull();
  }
});

test("speakers are searched among the voices, or added by a name", async () => {
  await press("Add speaker", form());
  await shows("No voices yet");
  const search = () => dialog().querySelector<HTMLInputElement>("input")!;
  await type(search(), "語り手");
  await submit(search());
  await press("Add 1", dialog());
  await act(() =>
    vi.waitFor(() => expect(form().querySelector('[aria-label="語り手"]')).not.toBeNull()),
  );
  await press("Undo");
});

const next = () => field("Next line");
const above = () => next().closest(".entry")!.previousElementSibling?.querySelector("input")?.value;
const inputs = () => [
  ...container.querySelectorAll<HTMLInputElement>("[data-row] > .text > input"),
];
// Another plugin shows something there too.
const speakerOf = (input: HTMLInputElement) =>
  input.closest(".entry")!.querySelector('.avatar [aria-label^="Speaker"]')?.ariaLabel;
const avatars = () => inputs().map(speakerOf);
const form = () => next().closest<HTMLElement>(".entry")!;
const write = async (text: string) => {
  await type(next(), text);
  await enter(next());
};
const marked = () => find("[role=toolbar]", "Selection");
const wait = () => act(() => new Promise((resolve) => setTimeout(resolve, 60)));

test("the form for the next line stays when the line above it is undone or deleted", async () => {
  expect(lines()).toEqual(["一", "二", "おわり"]);
  await enter(inputs()[0]!);
  await wait();
  await write("間");
  await write("間の次");
  expect(lines()).toEqual(["一", "間", "間の次", "二", "おわり"]);
  expect(above()).toBe("間の次");
  await press("Undo");
  expect(above()).toBe("間");
  await press("Undo");
  expect(above()).toBe("一");
  await write("また間");
  expect(lines()).toEqual(["一", "また間", "二", "おわり"]);

  await press("Undo");
  await press("Pick row 1");
  await press("Delete", marked());
  expect(lines()).toEqual(["二", "おわり"]);
  expect(above()).toBe("おわり");
  await press("Undo");
});

test("a Script without any line can still be written", async () => {
  await enter(inputs()[1]!);
  await wait();
  for (const row of inputs()) await press(`Pick ${row.ariaLabel}`);
  await press("Delete", marked());
  expect(lines()).toEqual([]);
  expect(marked()).toBeUndefined();
  await write("最初から");
  expect(lines()).toEqual(["最初から"]);
  await press("Undo");
  await press("Undo");
  expect(lines()).toEqual(["一", "二", "おわり"]);
});

test("marked rows that are gone are not marked anymore", async () => {
  await write("消える行");
  const [first, last] = [inputs()[0]!, inputs().at(-1)!];
  await press(`Pick ${first.ariaLabel}`);
  await press(`Pick ${last.ariaLabel}`);
  expect(marked()!.textContent).toContain("2 lines");
  await press("Undo");
  expect(marked()!.textContent).toContain("1 line");
  await press("Clear selection");
});

test("the picked rows are copied, merged and given a speaker together", async () => {
  const before = lines();
  const speakersBefore = avatars();
  await press("Pick row 1");
  await press("Pick row 2");
  const speakers = () => marked()!.querySelector<HTMLElement>(".speakers")!;
  await act(() => vi.waitFor(() => expect(speakers().querySelector("button")).not.toBeNull()));
  await press("Speaker A", speakers());
  expect(avatars().slice(0, 2)).toEqual(["Speaker A", "Speaker A"]);
  await press("Clear selection");
  await press("Pick row 1");
  await press("Speaker B", speakers());
  await press("Pick row 2");
  const outlined = [...speakers().querySelectorAll(".mixed [data-pressed]")];
  expect(outlined.map(({ ariaLabel }) => ariaLabel)).toEqual(["Speaker A", "Speaker B"]);
  await shows("Mixed");

  const chord = (key: string, ctrlKey: boolean) =>
    act(async () => {
      marked()!.dispatchEvent(new KeyboardEvent("keydown", { key, ctrlKey, bubbles: true }));
      await new Promise((resolve) => setTimeout(resolve, 40));
    });
  await chord("d", true);
  expect(lines()).toEqual([...before.slice(0, 2), ...before.slice(0, 2), ...before.slice(2)]);
  await press("Undo");
  await press("Merge", marked());
  expect(lines()).toEqual([before.slice(0, 2).join(""), ...before.slice(2)]);
  expect(marked()).toBeUndefined();
  for (let step = 0; step < 3; step++) await press("Undo");
  expect(lines()).toEqual(before);
  expect(avatars()).toEqual(speakersBefore);
});

test("the next line has the speaker of the one before it, or the one that is chosen", async () => {
  await press("Pick row 1");
  await press("Speaker A", marked()!);
  await press("Clear selection");
  await enter(inputs()[0]!);
  await wait();
  const on = () => form().querySelector(".speakers [data-pressed]")?.ariaLabel;
  await act(() => vi.waitFor(() => expect(on()).toBe("Speaker A")));
  await write("same");
  expect(speakerOf(inputs()[1]!)).toBe("Speaker A");
  await act(() => vi.waitFor(() => expect(on()).toBe("Speaker A")));
  await press("Speaker C", form());
  await write("other");
  expect(speakerOf(inputs()[2]!)).toBe("Speaker C");
  for (let step = 0; step < 4; step++) await press("Undo");
});

test("replacing needs matches of what is typed now", async () => {
  const before = lines();
  await press("Find and replace");
  await press("Show replace");
  const bar = document.querySelector<HTMLFormElement>(".find-bar")!;
  const replace = () =>
    [...bar.querySelectorAll("button")].find(({ textContent }) => textContent === "Replace")!;
  const search = () =>
    act(async () => {
      bar.requestSubmit();
      await new Promise((resolve) => setTimeout(resolve, 20));
    });
  await type(field("Find"), "一");
  await type(field("Replace with"), "壱");
  expect(replace().disabled).toBe(true);
  await search();
  expect(replace().disabled).toBe(false);
  for (const query of ["", "二"]) {
    await type(field("Find"), query);
    expect(replace().disabled).toBe(true);
    await act(async () => replace().click());
    expect(lines()).toEqual(before);
  }
  await type(field("Find"), "一");
  await act(async () => {
    replace().click();
    await new Promise((resolve) => setTimeout(resolve, 40));
  });
  expect(lines()).toEqual(["壱", ...before.slice(1)]);

  const escape = (isComposing: boolean) =>
    act(async () =>
      field("Find").dispatchEvent(
        new KeyboardEvent("keydown", { key: "Escape", bubbles: true, isComposing }),
      ),
    );
  await escape(true);
  expect(document.querySelector(".find-bar")).not.toBeNull();
  await escape(false);
  expect(document.querySelector(".find-bar")).toBeNull();
});

test("the Script stays where it was after a look at another screen", async () => {
  await press("demo-50000");
  await hasRows(50_000);
  await act(async () => {
    rows().scrollTop = 40_000 * 50;
    rows().dispatchEvent(new Event("scroll", { bubbles: true }));
    await new Promise((resolve) => setTimeout(resolve, 50));
  });
  expect(field("row 40001")).not.toBeNull();
  await press("Export");
  await press("Script");
  expect(rows().scrollTop).toBe(40_000 * 50);
  expect(field("row 40001")).not.toBeNull();
});

test("the form follows many pasted lines out of the loaded rows, and back when they are undone", async () => {
  const scroll = () =>
    act(async () => {
      rows().dispatchEvent(new Event("scroll", { bubbles: true }));
      await new Promise((resolve) => setTimeout(resolve, 60));
    });
  await enter(field("row 40010"));
  await wait();
  await paste(Array.from({ length: 300 }, (_, at) => `貼り付け ${at + 1}`).join("\n"));
  await press("Add 300", dialog());
  await hasRows(50_300);
  await wait();
  expect(rows().scrollTop).toBe((40_010 + 299) * 50);
  await scroll();
  expect(above()).toBe("貼り付け 300");
  await write("続き");
  expect(above()).toBe("続き");
  for (const count of [50_300, 50_000]) {
    await press("Undo");
    await hasRows(count);
  }
  await wait();
  await scroll();
  expect(above()).toBe("Line 40010");
});

test("the Scripts tell what is in them, and are found by their lines", async () => {
  await press("Default Project");
  await shows("Edited");
  const listed = () => [...container.querySelectorAll("tbody tr")].map((row) => row.textContent);
  await act(() => vi.waitFor(() => expect(listed().join()).toContain("Hello")));
  const search = container.querySelector<HTMLInputElement>("[type=search]")!;
  await type(search, "LOVELY");
  await vi.waitFor(async () => {
    // What the timer changes is rendered only at the end of an act.
    await act(() => new Promise((resolve) => setTimeout(resolve, 20)));
    expect(listed()).toHaveLength(1);
  });
  expect(container.querySelector("tbody mark")!.textContent).toBe("lovely");
  await type(search, "");
});

const listed = () => [...container.querySelectorAll("tbody strong")].map((it) => it.textContent);
const alert = () => document.querySelector<HTMLElement>("[role=alertdialog]")!;

test("a Script is renamed and deleted from the list, also while it is open", async () => {
  const choose = async (script: string, label: string) => {
    await press(`More about ${script}`);
    await press(label, document, "[role=menuitem]");
  };
  const open = async () => {
    await press("default");
    await hasRows(4);
  };
  await open();
  await press("Default Project");
  await shows("Edited");
  await choose("default", "Rename…");
  const input = dialog().querySelector("input")!;
  expect(input.value).toBe("default");
  await type(input, "demo-50000");
  await press("Rename", dialog());
  await shows("there is a Script of this name already");
  await type(input, "Pilot");
  await press("Rename", dialog());
  await vi.waitFor(() => expect(listed()).toContain("Pilot"));
  expect(listed()).not.toContain("default");
  await press("Pilot");
  await hasRows(4);

  await press("Default Project");
  await shows("Edited");
  await choose("Pilot", "Delete…");
  expect(alert().textContent).toContain("Delete “Pilot”?");
  await press("Cancel", alert());
  expect(listed()).toContain("Pilot");
  await choose("Pilot", "Delete…");
  await press("Delete", alert());
  await act(() => vi.waitFor(() => expect(listed()).not.toContain("Pilot")));
  expect(document.body.textContent).not.toContain("went wrong");
});

test("the files of the Project are listed, filtered and searched", async () => {
  const files = () => [...container.querySelectorAll(".assets strong")].map((it) => it.textContent);
  await press("Assets");
  await shows("Door.wav");
  expect(files()).toEqual(["Door.wav", "Rain.wav", "Test face.png"]);
  await press("Images");
  expect(files()).toEqual(["Test face.png"]);
  await press("Video");
  await shows("Nothing found");
  await press("All");
  await type(container.querySelector<HTMLInputElement>("[type=search]")!, "rain");
  expect(files()).toEqual(["Rain.wav"]);
  await press("Scripts");
});

test("a Project is renamed", async () => {
  await press("Projects");
  await press("More about Test Project");
  await press("Rename…", document, "[role=menuitem]");
  await type(dialog().querySelector("input")!, "Second season");
  await press("Rename", dialog());
  await shows("Second season");
  await press("Default ProjectThis window");
});

test("a moved Project is located, and a plain folder becomes one only when asked", async () => {
  const open = vi.fn<typeof globalThis.open>(() => null);
  vi.stubGlobal("open", open);
  await press("Projects");
  await shows("Folder not found");
  await press("Locate");
  await type(dialog().querySelector("input")!, "/elsewhere/moved");
  await press("Locate", dialog());
  await act(() => vi.waitFor(() => expect(document.body.textContent).not.toContain("not found")));

  await press("Add Project");
  await press("Open folder", document, "[role=menuitem]");
  await type(dialog().querySelector("input")!, "/somewhere/plain folder");
  await press("Open", dialog());
  await shows("Not a Project yet");
  expect(dialog().textContent).toContain("plain folder");
  expect(open).not.toHaveBeenCalled();
  await press("Create Project here", dialog());
  await vi.waitFor(() => expect(open).toHaveBeenCalled());
});

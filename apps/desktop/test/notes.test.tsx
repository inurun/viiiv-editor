// @vitest-environment jsdom
import { act } from "react";
import { createRoot } from "react-dom/client";
import { beforeAll, expect, test, vi } from "vitest";

import { App } from "../src/App";
// Loaded on the first request otherwise, which takes too long on a busy machine.
import "../src/devHost";
import { ipc, manager } from "../src/ipc";

const PLUGIN = "viiiv.cloud-check";
const container = document.body.appendChild(document.createElement("div"));

const until = (check: () => void) => act(() => vi.waitFor(check, 3_000));
const shows = (text: string) => until(() => expect(document.body.textContent).toContain(text));
const buttons = (label: string, within: ParentNode = document) =>
  [...within.querySelectorAll<HTMLElement>("button, [role=tab]")].filter(
    (it) => it.textContent === label || it.ariaLabel === label,
  );

async function press(label: string, within?: ParentNode) {
  const [found] = buttons(label, within);
  if (!found) throw new Error(`no button ${label}`);
  await act(async () => {
    found.click();
    await new Promise((resolve) => setTimeout(resolve, 20));
  });
}
const field = (id: number) =>
  document.querySelector<HTMLInputElement>(`input[aria-label="row ${id}"]`)!;
const line = (id: number) => field(id).closest<HTMLElement>("[data-row]")!;
const list = () => document.querySelector<HTMLElement>(".review > .notes")!;
const keys = (key: string) =>
  act(async () => {
    const init = { key, ctrlKey: true, shiftKey: true, bubbles: true };
    document.body.dispatchEvent(new KeyboardEvent("keydown", init));
  });

beforeAll(async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  HTMLCanvasElement.prototype.getContext = () => null;
  await act(async () => createRoot(container).render(<App />));
  await until(() => expect(field(1)).not.toBeNull());
});

test("a check is offered, asks for access and says what it sends", async () => {
  await press("Suggestions");
  await shows("No suggestions");
  expect(buttons("Get a Plugin that checks the Script")).toHaveLength(1);
  const { offers } = await ipc.store();
  const offer = offers.find(({ id }) => id === PLUGIN)!;
  expect(offer.category).toBe("writing");
  await act(() => manager.install(offer));
  await shows("Needs access");
  await press("Review access");
  await shows("text of this Script to the viiiv Cloud with your account");
  await shows("Guests who can edit this Script can use it too");
  await press("Allow");
});

test("the shortcut starts a check, which marks the lines and fills the list", async () => {
  await press("Timeline");
  await keys("T");
  await shows("Checking typos: done, 3 lines");
  await until(() => expect(buttons("Suggestions 1")).toHaveLength(1));
  expect(buttons("Issues 1")).toHaveLength(1);
  expect(list().textContent).toContain("What a beautiful day");
  expect(line(3).querySelector(".noted .suggestion")!.textContent).toBe("lovely");
  expect(line(4).querySelector(".noted .issue")!.textContent).toBe("begin");
});

test("a suggestion changes the line only when a person accepts it, and undo brings it back", async () => {
  expect(field(3).value).toBe("What a lovely day");
  await act(async () => field(3).focus());
  await press("Accept", line(3).querySelector(".note-card")!);
  await until(() => expect(field(3).value).toBe("What a beautiful day"));
  expect(document.activeElement).toBe(field(3));
  expect(line(3).querySelector(".note-card")).toBeNull();
  await shows("No suggestions");
  await press("Undo (your changes)");
  await until(() => expect(field(3).value).toBe("What a lovely day"));
  expect(line(3).querySelector(".note-card")!.textContent).toContain("What a beautiful day");
});

test("the suggestions of all kinds are accepted at once, or only those of one", async () => {
  await press("Check readings");
  await shows("Checking readings: done, 3 lines");
  await until(() => expect(buttons("Suggestions 2")).toHaveLength(1));
  expect(buttons("Category")).toHaveLength(1);
  await press("Accept all");
  await until(() => expect(field(2).value).toBe("Hullo"));
  expect(field(3).value).toBe("What a beautiful day");
  await press("Undo (your changes)");
  await until(() => expect(field(2).value).toBe("Hello"));
  expect(field(3).value).toBe("What a lovely day");
  await press("Dismiss", list());
  await until(() => expect(buttons("Suggestions 1")).toHaveLength(1));
  expect(field(2).value).toBe("Hello");
});

test("issues can only be dismissed", async () => {
  await press("Issues 1");
  await shows("Let’s begin");
  expect(buttons("Accept all")).toHaveLength(0);
  expect(buttons("Accept", list())).toHaveLength(0);
  await press("Dismiss all");
  await shows("No issues");
  expect(line(4).querySelector(".noted")).toBeNull();
});

test("a check that fails says why, and writing goes on", async () => {
  await act(async () => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(
      field(4),
      "Now offline",
    );
    field(4).dispatchEvent(new Event("input", { bubbles: true }));
  });
  await keys("T");
  await shows("Checking typos: Can’t reach the viiiv Cloud");
  expect(document.querySelector(".check [role=alert]")).not.toBeNull();
  expect(field(4).readOnly).toBe(false);
});

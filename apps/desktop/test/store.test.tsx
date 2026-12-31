// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { wordsOf } from "@viiiv/i18n";
import { act } from "react";
import { createRoot } from "react-dom/client";
import { beforeAll, expect, test, vi } from "vitest";

// Loaded on the first request otherwise, which takes too long on a busy machine.
import "../src/devHost";
import { PluginsScreen } from "../src/screens/PluginsScreen";
import { SettingsScreen } from "../src/screens/SettingsScreen";
import { StoreScreen } from "../src/screens/StoreScreen";

const container = document.body.appendChild(document.createElement("div"));
const text = () => container.textContent;
const shows = (expected: string) =>
  act(() => vi.waitFor(() => expect(text()).toContain(expected), 3_000));
const section = (label: string) => container.querySelector<HTMLElement>(`[aria-label="${label}"]`)!;
const dialog = () => document.querySelector<HTMLElement>("[role=dialog], [role=alertdialog]")!;

async function press(label: string, within: ParentNode = container) {
  const buttons = [...within.querySelectorAll("button")];
  const button = buttons.find((found) => found.textContent === label);
  if (!button) throw new Error(`no button ${label} in ${within.textContent}`);
  await act(async () => button.click());
}

const toggle = (within: ParentNode) =>
  act(async () => within.querySelector<HTMLElement>("[role=switch]")!.click());

beforeAll(async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  const queries = { retry: false, staleTime: Infinity };
  const client = new QueryClient({ defaultOptions: { queries } });
  await act(async () =>
    createRoot(container).render(
      <QueryClientProvider client={client}>
        <PluginsScreen isOnline query="" workspace={null} />
        <StoreScreen query="" />
        <SettingsScreen
          back={() => {}}
          isElsewhere={false}
          isOnline
          project={undefined}
          shared={null}
          workspace={null}
        />
      </QueryClientProvider>,
    ),
  );
  await act(() => vi.waitFor(() => expect(section("Installed Plugins")).not.toBeNull(), 3_000));
});

test("opening the store asks for the catalog and shows every category", async () => {
  await shows("Up to date");
  expect(section("Installed Plugins").textContent).toContain("Plain Speaker");
  const listed = (category: string) =>
    [...section(category).querySelectorAll("article")].map((it) => it.ariaLabel);
  expect(listed("Speakers")).toEqual([
    "viiiv.voicevox",
    "viiiv.coeiroink",
    "viiiv.voisona",
    "viiiv.voicepeak",
    "viiiv.aivoice2",
    "viiiv.cloud-prosody",
  ]);
  expect(listed("Other")).toContain("com.example.third");
  await press("Speakers");
  expect(section("Other")).toBeNull();
  await press("Visuals");
  await shows("No Plugins found");
  await press("All");
  expect(section("Other")).not.toBeNull();

  const art = section("viiiv.voicevox").querySelector<HTMLElement>("[aria-label=VOICEVOX]")!;
  await act(async () => art.click());
  expect(section("viiiv.voicevox").textContent).toContain(
    "AddsSpeakers, Script settings, Line marks, Inspector",
  );
  await press("Store");
});

test("an update that asks for more is approved again before anything is granted", async () => {
  await press("Install", section("com.example.verified"));
  const plugin = () => section("Installed Plugins").querySelector(`[aria-label*=verified]`)!;
  // The access is asked for as soon as the plugin is there.
  await act(() => vi.waitFor(() => expect(dialog()).not.toBeNull()));
  expect(plugin().textContent).toContain("Needs access");
  expect(dialog().textContent).toContain("ReadData of pitch");
  await press("Allow", dialog());
  await vi.waitFor(() => expect(plugin().textContent).not.toContain("Needs access"));

  await press("Verified exampleA test Plugin", plugin());
  const detail = () => section("com.example.verified");
  expect(detail().textContent).toContain("Revoke");
  await press("Update to 0.2.0", detail());
  // What the new version adds is asked for at once, apart from what is allowed already.
  await act(() => vi.waitFor(() => expect(dialog()).not.toBeNull()));
  expect(dialog().textContent).toContain(wordsOf("en").access.updatedNote);
  const shown = "New accessReadData of speedAlready allowedReadData of pitch";
  expect(dialog().textContent).toContain(shown);
  await act(async () => dialog().querySelector<HTMLElement>("[aria-label=Close]")!.click());

  await vi.waitFor(() => expect(dialog()).toBeNull());
  expect(detail().textContent).toContain("Needs access");
  await press("Review access", detail());
  expect(dialog().textContent).toContain(shown);
  await press("Allow", dialog());
  await vi.waitFor(() => expect(dialog()).toBeNull());

  // Revoking after an update that asked for nothing more is no reason to ask as after an update.
  await press("Update to 0.3.0", detail());
  await act(() => vi.waitFor(() => expect(detail().textContent).toContain("Version0.3.0")));
  expect(dialog()).toBeNull();
  await press("Revoke", detail());
  await act(() => vi.waitFor(() => expect(detail().textContent).toContain("Needs access")));
  expect(dialog()).toBeNull();

  await toggle(detail());
  await vi.waitFor(() => expect(detail().textContent).not.toContain("Review access"));
  await press("Remove", detail());
  expect(dialog().textContent).toContain("What it saved in your Scripts stays");
  await press("Remove", dialog());
  await vi.waitFor(() => expect(section("Installed Plugins")).not.toBeNull());
  expect(section("Installed Plugins").textContent).not.toContain("Verified example");
});

test("a third-party plugin is installed only after a warning", async () => {
  await press("Install", section("com.example.third"));
  expect(dialog().textContent).toContain("Not reviewed by viiiv");
  await press("Cancel", dialog());
  await vi.waitFor(() => expect(dialog()).toBeNull());

  await press("Install from file or URL");
  const setValue = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!;
  async function sideload(from: string) {
    const input = dialog().querySelector("input")!;
    await act(async () => {
      setValue.call(input, from);
      input.dispatchEvent(new Event("input", { bubbles: true }));
    });
    await press("Install", dialog());
  }
  expect(dialog().textContent).toContain("Not reviewed by viiiv");
  await sideload("http://example.com/a.wasm");
  await vi.waitFor(() => expect(dialog().textContent).toContain("not an https URL"));
  await sideload("/plugins/a.wasm");
  await act(() =>
    vi.waitFor(() => expect(dialog()?.textContent).toContain("Third-party · Not from the Store")),
  );
  const asked = () => section("com.example.sideloaded");
  expect(dialog().textContent).toContain("Runffmpeg");
  expect(dialog().querySelector('[role="alert"]')!.textContent).toBe(
    wordsOf("en").access.commandWarning,
  );
  await press("Allow", dialog());
  await vi.waitFor(() => expect(asked().textContent).not.toContain("Needs access"));
});

const app = () => section("viiiv app");

test("a new version of the app is shown and applied after a confirmation", async () => {
  const tab = [...container.querySelectorAll<HTMLElement>("[role=tab]")].find(
    ({ textContent }) => textContent === "Updates",
  )!;
  await act(async () => tab.click());
  expect(app().textContent).toContain("viiiv 0.0.0");
  expect(app().textContent).toContain("0.1.0 is available");
  await press("Update to 0.1.0", app());
  expect(dialog().textContent).toContain("restarts");
  await press("Update to 0.1.0", dialog());
  await act(() => vi.waitFor(() => expect(app().textContent).toContain("50%"), 3_000));
  expect(app().querySelectorAll("button:not([disabled])")).toHaveLength(0);
  await act(() => vi.waitFor(() => expect(app().textContent).toContain("Up to date"), 3_000));
  expect(app().textContent).toContain("viiiv 0.1.0");
});

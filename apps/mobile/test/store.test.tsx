// @vitest-environment jsdom
import { createValue, type Capability, type Offer, type Plugin } from "@viiiv/client";
import type { Store } from "@viiiv/client";
import { setLanguage, wordsOf } from "@viiiv/i18n";
import { act } from "react";
import { createRoot } from "react-dom/client";
import { beforeAll, expect, test, vi } from "vitest";

import { StoreButton } from "../src/StoreView";
import { alerts } from "./react-native";

const t = wordsOf("ja");

const offer = (id: string, tier: Offer["tier"], version = "0.1.0"): Offer => ({
  id,
  name: id,
  description: "",
  category: "other",
  surfaces: [],
  version,
  tier,
  sha256: version,
});

const plugin = (id: string, changed: Partial<Plugin>): Plugin => ({
  id,
  name: id,
  description: "",
  category: "other",
  surfaces: [],
  keepsSpeakers: false,
  shortcuts: [],
  version: "0.1.0",
  tier: "verified",
  isSideloaded: false,
  isEnabled: true,
  approved: [],
  pending: [],
  endpoints: [],
  programs: [],
  update: null,
  movedTo: null,
  ...changed,
});

const encodes: Capability = {
  "run-command": { name: "encode", program: "ffmpeg", args: ["path"], folder: "artifacts" },
};
const plain = plugin("plain", { tier: "built-in" });
const store = createValue<Store | null>({
  app: { version: "0.0.0", state: "available", release: { version: "0.1.0", notes: "" } },
  plugins: [
    plain,
    plugin("asks", { pending: [{ "read-ext": "pitch" }, encodes], movedTo: "official" }),
  ],
  offers: [offer("official", "official"), offer("third", "third-party")],
  catalog: { state: "unread" },
});
const done = () => vi.fn<() => Promise<void>>(async () => {});
const manager = {
  refresh: done(),
  install: done(),
  sideload: done(),
  remove: done(),
  enable: done(),
  approve: done(),
  revoke: done(),
  setOrigin: done(),
  setProgram: done(),
  setLogin: done(),
  reload: done(),
  updateApp: done(),
};

const container = document.body.appendChild(document.createElement("div"));
const root = createRoot(container);
const render = (isOnline: boolean) =>
  act(async () => root.render(<StoreButton host={{ store, manager }} isOnline={isOnline} />));
const buttons = (label: string) =>
  [...container.querySelectorAll("button")].filter((found) => found.textContent === label);
const press = (label: string) => act(async () => buttons(label)[0]!.click());

// Answers the native dialog.
async function answer(label: string, note: string) {
  const shown = alerts.pop()!;
  expect(shown.note).toBe(note);
  await act(async () => shown.choices.find(({ text }) => text === label)!.onPress?.());
}

beforeAll(async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  setLanguage("ja");
  await render(true);
});

test("the store asks for the catalog when a person opens it", async () => {
  expect(manager.refresh).not.toHaveBeenCalled();
  await press("プラグイン（許可待ち 1）");
  expect(manager.refresh).toHaveBeenCalledTimes(1);
  for (const shown of [
    t.tiers.official,
    t.tiers["third-party"],
    t.tiers["built-in"],
    t.tiers.verified,
    t.app.available("0.1.0"),
    t.shop.moved(t.tiers.official),
  ]) {
    expect(container.textContent).toContain(shown);
  }
});

test("exactly the shown capabilities are approved", async () => {
  expect(container.textContent).toContain(t.access.commandWarning);
  await press(t.access.allow);
  expect(manager.approve).toHaveBeenCalledWith("asks", [{ "read-ext": "pitch" }, encodes]);
});

test("only a plugin of a third party is installed after a warning", async () => {
  await press(t.mobile.installOf("official"));
  expect(manager.install).toHaveBeenCalledTimes(1);
  await press(t.mobile.installOf("third"));
  expect(manager.install).toHaveBeenCalledTimes(1);
  await answer(t.cancel, t.shop.thirdPartyWarning);
  expect(manager.install).toHaveBeenCalledTimes(1);
  await press(t.mobile.installOf("third"));
  await answer(t.install, t.shop.thirdPartyWarning);
  expect(manager.install).toHaveBeenLastCalledWith(offer("third", "third-party"));
});

test("a built-in plugin cannot be removed, and a failed removal is told", async () => {
  expect(buttons(t.mobile.disable)).toHaveLength(2);
  expect(buttons(t.remove)).toHaveLength(1);
  manager.remove.mockImplementationOnce(() => Promise.reject("接続が切れました"));
  await press(t.remove);
  await answer(t.remove, t.shop.removalNote);
  expect(manager.remove).toHaveBeenCalledWith("asks");
  expect(container.textContent).toContain("接続が切れました");
});

test("the app of the PC is updated to the shown version after a confirmation", async () => {
  await press(t.updateTo("0.1.0"));
  expect(alerts.at(-1)!.note).toBe(t.app.updateNote);
  await answer(t.plugin.update, alerts.at(-1)!.note);
  expect(manager.updateApp).toHaveBeenCalledWith("0.1.0");
});

test("an update asks at once for what it needs beyond what is allowed", async () => {
  const [pitch, speed]: Capability[] = [{ "read-ext": "pitch" }, { "read-ext": "speed" }];
  const before = store.get()!;
  const show = (changed: Partial<Plugin>) =>
    act(async () => store.set({ ...before, plugins: [plugin("old", changed)] }));
  const update = offer("old", "verified", "0.2.0");
  await show({ approved: [pitch!], update });
  manager.install.mockImplementationOnce(() => Promise.reject("改ざん"));
  await press(t.updateTo("0.2.0"));
  expect(container.textContent).toContain("改ざん");
  expect(container.textContent).not.toContain(t.access.updatedNote);

  manager.install.mockImplementationOnce(async () => {
    await show({ version: "0.2.0", approved: [pitch!], pending: [speed!] });
  });
  await press(t.updateTo("0.2.0"));
  expect(manager.install).toHaveBeenLastCalledWith(update);
  for (const shown of [t.access.updatedNote, t.access.titleNew, t.access.allowedBefore]) {
    expect(container.textContent).toContain(shown);
  }
  await act(async () => buttons(t.access.allow).at(-1)!.click());
  expect(manager.approve).toHaveBeenLastCalledWith("old", [speed]);
  await show({ version: "0.2.0", approved: [pitch!, speed!] });
  expect(container.textContent).not.toContain(t.access.updatedNote);
  await show({ version: "0.2.0", pending: [pitch!, speed!] });
  expect(container.textContent).not.toContain(t.access.updatedNote);
  await act(async () => store.set(before));
});

test("revoking after an update that asked for nothing more opens no sheet", async () => {
  const pitch: Capability = { "read-ext": "pitch" };
  const before = store.get()!;
  const show = (changed: Partial<Plugin>) =>
    act(async () => store.set({ ...before, plugins: [plugin("old", changed)] }));
  await show({ approved: [pitch], update: offer("old", "verified", "0.2.0") });
  await press(t.updateTo("0.2.0"));
  // The store may tell of the new version only after the update has ended.
  await show({ version: "0.2.0", approved: [pitch] });
  await press(t.access.revoke);
  expect(manager.revoke).toHaveBeenLastCalledWith("old");
  await show({ version: "0.2.0", pending: [pitch] });
  expect(container.textContent).not.toContain(t.access.updatedNote);
  expect(buttons(t.access.allow)).toHaveLength(1);
  await act(async () => store.set(before));
});

test("revoking after a new plugin was allowed opens no sheet", async () => {
  const pitch: Capability = { "read-ext": "pitch" };
  const before = store.get()!;
  const show = (changed: Partial<Plugin>) =>
    act(async () => store.set({ ...before, plugins: [plugin("official", changed)] }));
  await press(t.mobile.installOf("official"));
  await show({ pending: [pitch] });
  expect(buttons(t.access.allow)).toHaveLength(2);
  await show({ approved: [pitch] });
  await show({ pending: [pitch] });
  expect(buttons(t.access.allow)).toHaveLength(1);
  await act(async () => store.set(before));
});

test("a lost connection is told", async () => {
  await render(false);
  expect(container.textContent).toContain("PC に接続していません");
});

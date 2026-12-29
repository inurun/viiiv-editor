// @vitest-environment jsdom
import {
  COMMAND_WARNING,
  createValue,
  REMOVAL_NOTE,
  THIRD_PARTY_WARNING,
  type Capability,
  type Offer,
  type Plugin,
} from "@viiiv/client";
import type { Store } from "@viiiv/client";
import { act } from "react";
import { createRoot } from "react-dom/client";
import { beforeAll, expect, test, vi } from "vitest";

import { StoreButton } from "../src/StoreView";
import { alerts } from "./react-native";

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
  shortcuts: [],
  version: "0.1.0",
  tier: "verified",
  isSideloaded: false,
  isEnabled: true,
  approved: [],
  pending: [],
  endpoints: [],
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
  await render(true);
});

test("the store asks for the catalog when a person opens it", async () => {
  expect(manager.refresh).not.toHaveBeenCalled();
  await press("Plugin（許可待ち 1）");
  expect(manager.refresh).toHaveBeenCalledTimes(1);
  for (const shown of [
    "Official",
    "Third-party",
    "Built-in",
    "Verified",
    "0.1.0 is available",
    "The Store now lists it as Official",
  ]) {
    expect(container.textContent).toContain(shown);
  }
});

test("exactly the shown capabilities are approved", async () => {
  expect(container.textContent).toContain(COMMAND_WARNING);
  await press("許可する");
  expect(manager.approve).toHaveBeenCalledWith("asks", [{ "read-ext": "pitch" }, encodes]);
});

test("only a plugin of a third party is installed after a warning", async () => {
  await press("official を入れる");
  expect(manager.install).toHaveBeenCalledTimes(1);
  await press("third を入れる");
  expect(manager.install).toHaveBeenCalledTimes(1);
  await answer("やめる", THIRD_PARTY_WARNING);
  expect(manager.install).toHaveBeenCalledTimes(1);
  await press("third を入れる");
  await answer("入れる", THIRD_PARTY_WARNING);
  expect(manager.install).toHaveBeenLastCalledWith(offer("third", "third-party"));
});

test("a built-in plugin cannot be removed, and a failed removal is told", async () => {
  expect(buttons("無効にする")).toHaveLength(2);
  expect(buttons("削除")).toHaveLength(1);
  manager.remove.mockImplementationOnce(() => Promise.reject("接続が切れました"));
  await press("削除");
  await answer("削除", REMOVAL_NOTE);
  expect(manager.remove).toHaveBeenCalledWith("asks");
  expect(container.textContent).toContain("接続が切れました");
});

test("the app of the PC is updated to the shown version after a confirmation", async () => {
  await press("0.1.0 に更新");
  expect(alerts.at(-1)!.note).toContain("viiiv restarts on the PC");
  await answer("更新する", alerts.at(-1)!.note);
  expect(manager.updateApp).toHaveBeenCalledWith("0.1.0");
});

test("a lost connection is told", async () => {
  await render(false);
  expect(container.textContent).toContain("PC に接続していません");
});

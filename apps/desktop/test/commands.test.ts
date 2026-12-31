import type { Plugin, PluginShortcuts, Shortcut, Store, Tier } from "@viiiv/client";
import { englishOf } from "@viiiv/i18n";
import { expect, test } from "vitest";

import { commandsOf, CORE, problemOf, resolve, type Command } from "../src/commands/commands";
import type { Chosen } from "../src/ipc";

const shortcut = (keys: string | null, name = "run"): Shortcut => ({
  name,
  title: name,
  description: null,
  keys,
  when: "script",
  surface: "export-target",
  action: name,
});
const plugin = (
  id: string,
  tier: Tier,
  keys: string | null,
  changed: Partial<Plugin> = {},
): Plugin => ({
  id,
  name: id,
  description: "",
  category: "other",
  surfaces: ["export-target"],
  keepsSpeakers: false,
  shortcuts: [shortcut(keys)],
  version: "1.0.0",
  tier,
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
const store = (...plugins: Plugin[]) => ({ plugins }) as unknown as Store;

const own = (commands: readonly Command[]) => commands.slice(CORE.length).map(({ id }) => id);

function resolved(plugins: Plugin[], chosen: Chosen = {}) {
  const { bindings, owners } = resolve(commandsOf(store(...plugins), null), chosen);
  return {
    owner: (keys: string) => owners.get(keys)?.id,
    rivals: (id: string) =>
      bindings
        .find(({ command }) => command.id === id)!
        .rivals.map((rival) => ({ ...rival, name: englishOf(rival.name) })),
  };
}

test("every command of the app has an id of its own and keys that nothing else wants", () => {
  expect(new Set(CORE.map(({ id }) => id)).size).toBe(CORE.length);
  const { bindings } = resolve(CORE, {});
  expect(bindings.flatMap(({ rivals }) => rivals)).toEqual([]);
  for (const command of CORE) {
    for (const keys of command.keys) expect(problemOf(keys, command)).toBe("");
  }
});

test("a more trusted plugin gets the keys that several suggest", () => {
  const third = plugin("a.third", "third-party", "Mod+K");
  const official = plugin("viiiv.official", "official", "Mod+K");
  const builtIn = plugin("viiiv.z", "built-in", "Mod+K");
  expect(resolved([third]).owner("Mod+K")).toBe("a.third.run");
  expect(resolved([third, official]).owner("Mod+K")).toBe("viiiv.official.run");
  const { owner, rivals } = resolved([third, official, builtIn]);
  expect(owner("Mod+K")).toBe("viiiv.z.run");
  expect(rivals("a.third.run")).toEqual([
    { keys: "Mod+K", name: "run (viiiv.z)", isStronger: true },
  ]);
  expect(rivals("viiiv.z.run").map(({ isStronger }) => isStronger)).toEqual([false, false]);
});

test("a plugin never takes default keys of the app, or those of the system, by itself", () => {
  const thief = plugin("viiiv.thief", "built-in", "Mod+Z");
  expect(resolved([thief]).owner("Mod+Z")).toBe("core.undo");
  expect(resolved([thief]).rivals("viiiv.thief.run")).toEqual([
    { keys: "Mod+Z", name: "Undo", isStronger: true },
  ]);
  // Not even while nothing of the app has them.
  for (const chosen of [{ "core.undo": null }, { "core.undo": "Mod+U" }]) {
    expect(resolved([thief], chosen).owner("Mod+Z")).toBeUndefined();
  }
  const paste = resolved([plugin("viiiv.paste", "built-in", "Mod+V")]);
  expect(paste.owner("Mod+V")).toBeUndefined();
  expect(paste.rivals("viiiv.paste.run")[0]!.name).toBe("the system");
});

test("what a person has chosen comes first, and tells who loses the keys", () => {
  const exporter = plugin("viiiv.exporter", "built-in", "Mod+K");
  const { owner, rivals } = resolved([exporter], { "viiiv.exporter.run": "Mod+Z" });
  expect(owner("Mod+Z")).toBe("viiiv.exporter.run");
  expect(owner("Mod+K")).toBeUndefined();
  expect(rivals("core.undo")).toEqual([
    { keys: "Mod+Z", name: "run (viiiv.exporter)", isStronger: true },
  ]);
  expect(rivals("viiiv.exporter.run")).toEqual([
    { keys: "Mod+Z", name: "Undo", isStronger: false },
  ]);

  const moved = resolved([exporter], { "editor.find": "Mod+K" });
  expect(moved.owner("Mod+K")).toBe("editor.find");
  expect(moved.owner("Mod+F")).toBeUndefined();
  expect(resolved([], { "editor.find": null }).owner("Mod+F")).toBeUndefined();
});

test("a plugin that is off or waits for access has no keys at all", () => {
  const off = plugin("viiiv.off", "built-in", "Mod+K", { isEnabled: false });
  const waiting = plugin("viiiv.waiting", "built-in", "Mod+L", { pending: ["read-voices"] });
  const { owner, rivals } = resolved([off, waiting], { "viiiv.off.run": "Mod+Z" });
  for (const keys of ["Mod+K", "Mod+L"]) expect(owner(keys)).toBeUndefined();
  expect(owner("Mod+Z")).toBe("core.undo");
  expect(rivals("viiiv.off.run")).toEqual([]);
});

test("a guest has the commands that the Host tells about", () => {
  const told: PluginShortcuts = {
    id: "viiiv.subtitle",
    name: "Subtitles",
    tier: "built-in",
    shortcuts: [shortcut("Mod+Shift+S", "export")],
  };
  expect(own(commandsOf(null, null))).toEqual([]);
  expect(own(commandsOf(null, [told]))).toEqual(["viiiv.subtitle.export"]);
});

test("keys that fields, buttons or the system need are refused", () => {
  const [undo, copy] = ["core.undo", "editor.copyLines"].map((id) =>
    CORE.find((command) => command.id === id)!,
  );
  for (const keys of ["Mod+V", "Mod+C", "Enter", "Shift+Tab", "Space"]) {
    expect(problemOf(keys, undo!), keys).not.toBe("");
  }
  for (const keys of ["Mod+Enter", "Mod+K", "F5"]) expect(problemOf(keys, undo!), keys).toBe("");
  expect(problemOf("Mod+C", copy!)).toBe("");
});

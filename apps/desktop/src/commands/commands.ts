import type { PluginShortcuts, Shortcut, Store, Tier } from "@viiiv/client";

import type { Chosen } from "../ipc";
import { IS_MAC, isBare } from "../keys";

// Where a person has to be. Each place includes those after it, so two commands with the same keys always meet.
export type When = "app" | Shortcut["when"];

export type Command = {
  id: string;
  title: string;
  description: string | null;
  // The name of the plugin. Null for the app itself.
  source: string | null;
  // Whose default keys come first. The app has 1.
  rank: number;
  keys: readonly string[];
  when: When;
  // Why it cannot run at all. Empty if it can.
  off: string;
  // Runs again and again while the keys are held.
  isRepeated: boolean;
  target: ({ plugin: string } & Pick<Shortcut, "surface" | "action">) | null;
};

const core = (
  id: string,
  title: string,
  when: When,
  keys: readonly string[] = [],
  isRepeated = false,
): Command => ({
  id,
  title,
  description: null,
  source: null,
  rank: 1,
  keys,
  when,
  off: "",
  isRepeated,
  target: null,
});

export const CORE: readonly Command[] = [
  core("core.undo", "Undo", "script", ["Mod+Z"], true),
  core("core.redo", "Redo", "script", IS_MAC ? ["Mod+Shift+Z"] : ["Mod+Shift+Z", "Mod+Y"], true),
  core("core.openScript", "Open Script", "script", ["Mod+1"]),
  core("core.openExport", "Open Export", "script", ["Mod+E"]),
  core("core.openScriptSettings", "Open Script settings", "script"),
  core("core.openSettings", "Open Settings", "app", ["Mod+,"]),
  core("core.toggleSidebar", "Open or close the sidebar", "script", ["Mod+B"]),
  core("core.toggleInspector", "Open or close the Inspector", "script", ["Mod+I"]),
  core("core.toggleBottomPanel", "Open or close the bottom panel", "script", ["Mod+J"]),
  core("editor.find", "Find and replace", "script", ["Mod+F"]),
  core("editor.play", "Play or pause", "script", ["Mod+P"]),
  core("editor.playFromHere", "Play from here", "row", ["Mod+Alt+P"]),
  core("editor.stop", "Stop playing", "script", ["Mod+."]),
  core("editor.updateVoices", "Update voices", "script"),
  core("editor.insertLineBelow", "Add line below", "row", ["Mod+Enter"]),
  core("editor.insertLineAbove", "Add line above", "row", ["Mod+Shift+Enter"]),
  core("editor.insertSectionAbove", "Section from here", "row"),
  core("editor.duplicateLines", "Duplicate", "row", ["Mod+D"]),
  core("editor.mergeLines", "Merge the picked lines", "row", ["Mod+Shift+J"]),
  core("editor.moveLinesUp", "Move up", "row", ["Alt+ArrowUp"], true),
  core("editor.moveLinesDown", "Move down", "row", ["Alt+ArrowDown"], true),
  core("editor.copyLines", "Copy the picked lines", "row", ["Mod+C"]),
  core("editor.deleteLines", "Delete", "row", ["Backspace", "Delete"]),
  core("editor.clearSelection", "Clear selection", "row", ["Escape"]),
];

const RANKS: Record<Tier, number> = {
  "built-in": 2,
  official: 3,
  verified: 4,
  "third-party": 4,
};

type Listed = PluginShortcuts & { off: string };

// Everything that is installed, or only what this person may run if they do not see the store.
export function commandsOf(
  store: Store | null,
  shortcuts: readonly PluginShortcuts[] | null,
): readonly Command[] {
  const plugins: readonly Listed[] = store
    ? store.plugins.map((plugin) => ({
        ...plugin,
        off: !plugin.isEnabled
          ? "The Plugin is off"
          : plugin.pending.length > 0
            ? "The Plugin needs access"
            : "",
      }))
    : (shortcuts ?? []).map((plugin) => ({ ...plugin, off: "" }));
  const commands = plugins.flatMap(({ id, name, tier, shortcuts: declared, off }) =>
    declared.map((it): Command => ({
      id: `${id}.${it.name}`,
      title: it.title,
      description: it.description,
      source: name,
      rank: RANKS[tier],
      keys: it.keys === null ? [] : [it.keys],
      when: it.when,
      off,
      isRepeated: false,
      target: { plugin: id, surface: it.surface, action: it.action },
    })),
  );
  const byRank = (a: Command, b: Command) => a.rank - b.rank || (a.id < b.id ? -1 : 1);
  commands.sort(byRank);
  return [...CORE, ...commands];
}

// The system or every text field uses them.
const RESERVED = new Set(
  ["A", "C", "V", "X", "H", "M", "Q", "W", "Shift+V"].map((keys) => `Mod+${keys}`),
);
const SYSTEM = "the system";

export type Rival = { keys: string; name: string; isStronger: boolean };
export type Binding = {
  command: Command;
  keys: readonly string[];
  isChosen: boolean;
  // Others that want the same keys. A stronger one gets them.
  rivals: readonly Rival[];
};

// Why a person cannot give these keys to the command. Empty if they can.
export function problemOf(keys: string, command: Command) {
  if (command.keys.includes(keys) && command.rank === 1) return "";
  if (RESERVED.has(keys)) return "The system or text fields use these keys";
  if (isBare(keys) && /(^|\+)(Enter|Escape|Space|Tab)$/.test(keys)) {
    return "Buttons and fields use this key. Add a modifier";
  }
  return "";
}

const nameOf = ({ title, source }: Command) => (source === null ? title : `${title} (${source})`);

// Who gets which keys: what a person has chosen, then the app, then plugins by their tier.
// What a plugin suggests never takes default keys of the app, even while a person has moved those.
export function resolve(commands: readonly Command[], chosen: Chosen) {
  const wants = commands.map((command) => {
    const own = chosen[command.id];
    const isChosen = own !== undefined;
    return {
      command,
      isChosen,
      rank: isChosen ? 0 : command.rank,
      keys: isChosen ? (own === null ? [] : [own]) : command.keys,
    };
  });
  const isKept = (keys: string, { isChosen, command }: (typeof wants)[number]) =>
    !isChosen &&
    command.rank > 1 &&
    (CORE.some((it) => it.keys.includes(keys)) || RESERVED.has(keys));

  const owners = new Map<string, Command>();
  // Sorting keeps the order among equals.
  const byRank = [...wants];
  byRank.sort((a, b) => a.rank - b.rank);
  for (const want of byRank) {
    if (want.command.off !== "") continue;
    for (const keys of want.keys) {
      if (!owners.has(keys) && !isKept(keys, want)) owners.set(keys, want.command);
    }
  }
  const bindings = wants.map((want): Binding => {
    const { command, isChosen, keys } = want;
    const rivals = keys.flatMap((it): Rival[] => {
      if (command.off !== "") return [];
      const owner = owners.get(it);
      if (isKept(it, want)) {
        const holder = CORE.find((other) => other.keys.includes(it));
        return [{ keys: it, name: holder ? nameOf(holder) : SYSTEM, isStronger: true }];
      }
      if (owner !== command) return [{ keys: it, name: nameOf(owner!), isStronger: true }];
      return wants
        .filter((other) => other !== want && other.command.off === "" && other.keys.includes(it))
        .map((other) => ({ keys: it, name: nameOf(other.command), isStronger: false }));
    });
    return { command, isChosen, keys, rivals };
  });
  return { bindings, owners };
}

export type Resolved = ReturnType<typeof resolve>;

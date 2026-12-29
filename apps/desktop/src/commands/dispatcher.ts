import { createValue } from "@viiiv/client";
import { useEffect, useEffectEvent, useSyncExternalStore } from "react";

import { belongToText, keysOf, showKeys } from "../keys";
import { CORE, resolve, type Command, type Resolved } from "./commands";

// Returns false if there is nothing to do here, so the keys do what they would without it.
export type Run = (event: KeyboardEvent, command: Command) => boolean | void;
type Find = (command: Command) => Run | undefined;

export const isTextField = (target: EventTarget | null): target is HTMLElement =>
  target instanceof HTMLElement &&
  (target.matches("input, textarea, select") || target.isContentEditable);

// A notice is a dialog to screen readers only.
const OVERLAYS = "[role$=dialog]:not(.toast), [role=menu], [role=listbox]";

export function createDispatcher() {
  const resolved = createValue<Resolved>(resolve(CORE, {}));
  const finders = new Set<Find>();
  // The keys that did something and may still be down.
  let held: string | null = null;

  return {
    resolved,
    add(find: Find) {
      finders.add(find);
      return () => void finders.delete(find);
    },
    press(event: KeyboardEvent) {
      if (event.defaultPrevented) return;
      const keys = keysOf(event);
      const command = keys === null ? undefined : resolved.get().owners.get(keys);
      if (!event.repeat) held = null;
      // They must not mean something else to the browser, even if a field or a dialog has the focus now.
      if (keys !== null && keys === held) event.preventDefault();
      if (keys === null || !command || (event.repeat && !command.isRepeated)) return;
      if (isTextField(event.target) && belongToText(keys)) return;
      if (document.querySelector(OVERLAYS)) return;
      for (const find of finders) {
        const run = find(command);
        if (!run) continue;
        if (run(event, command) === false) return;
        held = keys;
        event.preventDefault();
        return;
      }
    },
  };
}

// A window has one keyboard.
export const dispatcher = createDispatcher();

// The only listener for shortcuts of the window.
export function useShortcuts(resolved: Resolved) {
  useEffect(() => dispatcher.resolved.set(resolved), [resolved]);
  useEffect(() => {
    document.addEventListener("keydown", dispatcher.press);
    return () => document.removeEventListener("keydown", dispatcher.press);
  }, []);
}

// What the commands do while this is on the screen.
export function useCommands(find: Find) {
  const latest = useEffectEvent(find);
  useEffect(() => dispatcher.add((command) => latest(command)), []);
}

// How to show the keys of a command. Undefined if it has none.
export function useKeysOf(id: string) {
  return useSyncExternalStore(dispatcher.resolved.subscribe, () => {
    const { bindings, owners } = dispatcher.resolved.get();
    const binding = bindings.find(({ command }) => command.id === id);
    const keys = binding?.keys.find((it) => owners.get(it)?.id === id);
    return keys && showKeys(keys);
  });
}

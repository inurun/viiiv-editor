import type { Chosen } from "./ipc";

let chosen: Chosen = {};
let changed = () => {};

type Args = { command: string; keys: string | null; changed: () => void };

const commands: Record<string, (args: Args) => unknown> = {
  keybindings: () => chosen,
  watch_keybindings(args) {
    ({ changed } = args);
  },
  choose_keys({ command, keys }) {
    chosen = { ...chosen, [command]: keys };
    changed();
  },
  reset_keys({ command }) {
    const { [command]: _old, ...rest } = chosen;
    chosen = rest;
    changed();
  },
  reset_all_keys() {
    chosen = {};
    changed();
  },
};

export function runKeybindings(command: string, args: Record<string, unknown> | undefined) {
  const run = commands[command];
  return run && Promise.resolve(run(args as Args)).then((result) => result ?? null);
}

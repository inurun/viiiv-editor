import { createSlots, type Slots, type SlotValue } from "@viiiv/ui-tree";

// Remembers what the person saw when starting to edit, so the Host can refuse to hide a newer change.
export function createEdits(
  seen: (key: string) => number,
  send: (key: string, value: SlotValue, base: number) => Promise<void>,
): Slots {
  const bases = new Map<string, number>();
  const slots = createSlots((key, value) => send(key, value, bases.get(key) ?? seen(key)));
  return {
    ...slots,
    input(key, value) {
      if (slots.get(key)?.state !== "editing") bases.set(key, seen(key));
      slots.input(key, value);
    },
    async commit(key) {
      await slots.commit(key);
      if (!slots.get(key)) bases.delete(key);
    },
  };
}

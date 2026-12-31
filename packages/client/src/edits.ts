import { englishOf, textOf } from "@viiiv/i18n";
import { createSlots, type Slots, type SlotValue } from "@viiiv/ui-tree";

import { timeSlot } from "./panel.ts";
import { changeTime, type Time, type TimeEnd } from "./time.ts";

// How the Host refuses an edit that would hide a newer change.
const CONFLICT = "another device changed this first";

export const isConflict = (reason: unknown) => englishOf(textOf(reason)).includes(CONFLICT);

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
    async commitAll() {
      const isDone = await slots.commitAll();
      for (const key of bases.keys()) if (!slots.get(key)) bases.delete(key);
      return isDone;
    },
  };
}

// Sends what was refused once more, over whatever is there by now.
export function retrySlot(slots: Slots, key: string) {
  const slot = slots.get(key);
  if (slot?.state !== "rejected") return;
  slots.input(key, slot.value);
  void slots.commit(key);
}

// Sends one end of the time of a line together with what is typed at the other, so that neither undoes the other.
export async function sendTime(
  slots: Slots,
  { row, end, value }: { row: number; end: TimeEnd; value: SlotValue },
  time: Time | undefined,
  send: (time: Time) => Promise<void>,
) {
  const other = end === "startMs" ? "endMs" : "startMs";
  const typed = slots.get(timeSlot(row, other))?.value as string | undefined;
  await send(changeTime(time, { [end]: value, [other]: typed }));
  // It may have been refused only because of the end that has changed now.
  slots.discard(timeSlot(row, other));
}

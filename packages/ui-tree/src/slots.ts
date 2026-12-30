import { createListeners } from "./listeners.ts";
import type { UiNode } from "./tree.ts";

/** An empty list is `null`, because the Host cannot tell of what it is. */
export type SlotValue = string | number | boolean | readonly number[] | readonly string[] | null;

export type Slot =
  | { state: "editing"; value: SlotValue }
  // `reason` is what was thrown.
  | { state: "rejected"; value: SlotValue; reason: unknown };

export type Slots = ReturnType<typeof createSlots>;

export function slotValue<V extends SlotValue>(slot: Slot | undefined, value: V, fallback = value) {
  if (!slot) return value;
  return (slot.value as V | null) ?? fallback;
}

/** The values of a toggle group after a press on one of its options, in the order of the options. */
export function toggled(
  { options, isMultiple }: Extract<UiNode, { kind: "toggle-group" }>,
  values: readonly string[],
  pressed: string,
): SlotValue {
  const isOn = !values.includes(pressed);
  const chosen = options.flatMap(({ value }) => {
    const isKept = isMultiple && values.includes(value);
    return (value === pressed ? isOn : isKept) ? [value] : [];
  });
  return chosen.length > 0 ? chosen : null;
}

export function createSlots(send: (key: string, value: SlotValue) => Promise<void>) {
  const slots = new Map<string, Slot>();
  const listeners = createListeners<string>();
  const inFlight = new Set<string>();
  const queued = new Set<string>();
  const running = new Set<Promise<void>>();

  function set(key: string, slot: Slot | undefined) {
    if (slot) slots.set(key, slot);
    else slots.delete(key);
    listeners.notify(key);
  }

  async function run(key: string): Promise<void> {
    const slot = slots.get(key);
    if (slot?.state !== "editing") return;
    if (inFlight.has(key)) {
      queued.add(key);
      return;
    }
    inFlight.add(key);
    const sent = slot.value;
    try {
      await send(key, sent);
    } catch (error) {
      inFlight.delete(key);
      const isSuperseded = slots.get(key)?.value !== sent;
      const isQueued = queued.delete(key);
      if (!isSuperseded) set(key, { state: "rejected", value: sent, reason: error });
      else if (isQueued) await run(key);
      return;
    }
    inFlight.delete(key);
    if (slots.get(key)?.value === sent) {
      queued.delete(key);
      set(key, undefined);
    } else if (queued.delete(key)) {
      await run(key);
    }
  }

  function commit(key: string) {
    const commitment = run(key);
    running.add(commitment);
    return commitment.finally(() => running.delete(commitment));
  }

  return {
    get: (key: string) => slots.get(key),
    input(key: string, value: SlotValue) {
      set(key, { state: "editing", value });
    },
    commit,
    // Sends all that is being typed and waits for it, also for what was sent before.
    // Tells whether the Host took it.
    async commitAll() {
      const keys = [...slots].flatMap(([key, { state }]) => (state === "editing" ? [key] : []));
      for (const key of keys) void commit(key);
      await Promise.all(running);
      return keys.every((key) => slots.get(key)?.state !== "rejected");
    },
    discard(key: string) {
      if (slots.get(key)?.state === "rejected") set(key, undefined);
    },
    subscribe: listeners.subscribe,
  };
}

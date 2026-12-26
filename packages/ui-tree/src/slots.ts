export type SlotValue = string | number | readonly number[];

export type Slot =
  | { state: "editing"; value: SlotValue }
  | { state: "rejected"; value: SlotValue; reason: string };

export type Slots = ReturnType<typeof createSlots>;

export function createSlots(send: (key: string, value: SlotValue) => Promise<void>) {
  const slots = new Map<string, Slot>();
  const listeners = new Map<string, Set<() => void>>();
  const inFlight = new Set<string>();
  const queued = new Set<string>();

  function set(key: string, slot: Slot | undefined) {
    if (slot) slots.set(key, slot);
    else slots.delete(key);
    listeners.get(key)?.forEach((listener) => listener());
  }

  async function commit(key: string): Promise<void> {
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
      queued.delete(key);
      const value = slots.get(key)?.value ?? sent;
      set(key, { state: "rejected", value, reason: String(error) });
      return;
    }
    inFlight.delete(key);
    if (slots.get(key)?.value === sent) {
      queued.delete(key);
      set(key, undefined);
    } else if (queued.delete(key)) {
      await commit(key);
    }
  }

  return {
    get: (key: string) => slots.get(key),
    input(key: string, value: SlotValue) {
      set(key, { state: "editing", value });
    },
    commit,
    discard(key: string) {
      if (slots.get(key)?.state === "rejected") set(key, undefined);
    },
    subscribe(key: string, listener: () => void) {
      const current = listeners.get(key) ?? new Set();
      listeners.set(key, current.add(listener));
      return () => {
        current.delete(listener);
        if (current.size === 0) listeners.delete(key);
      };
    },
  };
}

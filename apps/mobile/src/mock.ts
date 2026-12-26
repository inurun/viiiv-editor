import { createSlots, type AccentLine, type SlotValue } from "@viiiv/ui-tree";

export const ROW_COUNT = 50_000;
const ROUND_TRIP_MS = 200;

export function createMock() {
  const edited = new Map<number, AccentLine>();
  const listeners = new Set<() => void>();
  let version = 0;

  const line = (id: number): AccentLine =>
    edited.get(id) ?? { id, text: `これは${id}行目の台詞です。` };

  async function send(key: string, value: SlotValue) {
    await new Promise((resolve) => setTimeout(resolve, ROUND_TRIP_MS));
    const [field, id] = key.split(":") as [keyof AccentLine, string];
    if (field === "text" && value === "") throw new Error("台詞が空です");
    edited.set(Number(id), { ...line(Number(id)), [field]: value ?? undefined });
    version++;
    listeners.forEach((listener) => listener());
  }

  return {
    line,
    slots: createSlots(send),
    version: () => version,
    subscribe(listener: () => void) {
      listeners.add(listener);
      return () => void listeners.delete(listener);
    },
  };
}

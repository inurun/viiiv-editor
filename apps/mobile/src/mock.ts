import { createListeners, createSlots, type AccentLine, type SlotValue } from "@viiiv/ui-tree";

export const ROW_COUNT = 50_000;
const ROUND_TRIP_MS = 200;

export function createMock() {
  const lines = new Map<number, AccentLine>();
  const listeners = createListeners<number>();

  function get(id: number) {
    const line = lines.get(id) ?? { id, text: `これは${id}行目の台詞です。` };
    lines.set(id, line);
    return line;
  }

  function put(line: AccentLine) {
    lines.set(line.id, line);
    listeners.notify(line.id);
  }

  async function send(key: string, value: SlotValue) {
    await new Promise((resolve) => setTimeout(resolve, ROUND_TRIP_MS));
    const [field, id] = key.split(":") as [keyof AccentLine, string];
    if (field === "text" && value === "") throw new Error("台詞が空です");
    put({ ...get(Number(id)), [field]: value ?? undefined });
  }

  return { get, put, subscribe: listeners.subscribe, slots: createSlots(send) };
}

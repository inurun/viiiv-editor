// In milliseconds from the start of the Script.
export type Time = { startMs?: number; endMs?: number };
export type TimeEnd = keyof Time;

const MS_PER_MINUTE = 60_000;
const MAX_MS = 2 ** 32 - 1;
const CLOCK = /^(?:(\d+):)?(?:(\d+):)?(\d+(?:\.\d+)?)$/;

export function formatTime(ms: number | undefined) {
  if (ms === undefined) return "";
  const seconds = ((ms % MS_PER_MINUTE) / 1_000).toFixed(3).padStart(6, "0");
  return `${Math.floor(ms / MS_PER_MINUTE)}:${seconds}`;
}

export const describeTime = ({ startMs, endMs }: Time) =>
  `${formatTime(startMs)}–${formatTime(endMs)}`;

// Reads `1:23.456`, `1:02:03` and seconds alone. An empty text is no time.
export function parseTime(text: string) {
  const trimmed = text.trim();
  if (trimmed === "") return undefined;
  const [, first, second, seconds] = CLOCK.exec(trimmed) ?? [];
  if (seconds === undefined) throw "時刻は 1:23.456 の形で入力してください";
  const minutes = second === undefined ? Number(first ?? 0) : Number(first) * 60 + Number(second);
  const ms = Math.round(minutes * MS_PER_MINUTE + Number(seconds) * 1_000);
  if (ms > MAX_MS) throw "時刻が長すぎます";
  return ms;
}

// The time of a line after a person has typed one end of it. `typed` is what waits for the other end.
export function changeTime(time: Time | undefined, typed: Partial<Record<TimeEnd, string>>): Time {
  const read = (end: TimeEnd) => (typed[end] === undefined ? time?.[end] : parseTime(typed[end]));
  const [startMs, endMs] = [read("startMs"), read("endMs")];
  if (startMs !== undefined && endMs !== undefined && endMs < startMs) {
    throw "終わりが始まりより前になります";
  }
  return { ...(startMs !== undefined && { startMs }), ...(endMs !== undefined && { endMs }) };
}

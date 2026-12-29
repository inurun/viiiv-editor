// In milliseconds from the start of the Script.
export type Time = { startMs?: number; endMs?: number };

const MS_PER_MINUTE = 60_000;

function format(ms: number | undefined) {
  if (ms === undefined) return "";
  const seconds = ((ms % MS_PER_MINUTE) / 1_000).toFixed(3).padStart(6, "0");
  return `${Math.floor(ms / MS_PER_MINUTE)}:${seconds}`;
}

export const describeTime = ({ startMs, endMs }: Time) => `${format(startMs)}–${format(endMs)}`;

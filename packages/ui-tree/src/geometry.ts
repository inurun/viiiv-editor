const clamp = (value: number, min: number, max: number) => Math.min(Math.max(value, min), max);

export function visibleRange(scrollTop: number, height: number, rowHeight: number, count: number) {
  const start = clamp(Math.floor(scrollTop / rowHeight), 0, count);
  const end = clamp(Math.ceil((scrollTop + height) / rowHeight), start, count);
  return { start, end };
}

type Loaded = { start: number; count: number };

// The rows to load for a list, or null while at least `margin` more rows are loaded on both sides.
export function rangeAround(
  visible: { start: number; end: number },
  { start, count }: Loaded,
  total: number,
  { buffer, margin }: { buffer: number; margin: number },
): Loaded | null {
  const isBuffered =
    (start === 0 || visible.start >= start + margin) &&
    (start + count >= total || visible.end <= start + count - margin);
  if (isBuffered) return null;
  return {
    start: Math.max(0, visible.start - buffer),
    count: visible.end - visible.start + 2 * buffer,
  };
}

export function barAt(x: number, width: number, count: number) {
  return clamp(Math.floor((x / width) * count), 0, count - 1);
}

export function valueAt(fraction: number, min: number, max: number) {
  return min + clamp(fraction, 0, 1) * (max - min);
}

export function paint(values: readonly number[], index: number, value: number) {
  return values.map((current, at) => (at === index ? value : current));
}

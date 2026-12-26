const clamp = (value: number, min: number, max: number) => Math.min(Math.max(value, min), max);

export function visibleRange(scrollTop: number, height: number, rowHeight: number, count: number) {
  const start = clamp(Math.floor(scrollTop / rowHeight), 0, count);
  const end = clamp(Math.ceil((scrollTop + height) / rowHeight), start, count);
  return { start, end };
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

import { useIsSelected, useRow, useSlot, useView, type Rows, type Selection } from "@viiiv/client";
import { visibleRange, type Slots } from "@viiiv/ui-tree";
import { memo, useEffect, useRef, type RefObject } from "react";

import type { Row } from "./ipc";

export const ROW_HEIGHT = 32;
const BUFFER = 50;
const MARGIN = 10;

export function RowList({
  rows,
  slots,
  selection,
  range,
  select,
  show,
  ref,
}: {
  rows: Rows<Row>;
  slots: Slots;
  selection: Selection;
  range: RefObject<{ start: number; count: number }>;
  select: (id: number) => void;
  show: (start: number, count: number) => void;
  ref: RefObject<HTMLDivElement | null>;
}) {
  const view = useView(rows);
  const element = useRef<HTMLDivElement | null>(null);

  function follow() {
    const list = element.current;
    if (!list) return;
    const visible = visibleRange(list.scrollTop, list.clientHeight, ROW_HEIGHT, view.total);
    const { start, count } = range.current;
    const isBuffered =
      (start === 0 || visible.start >= start + MARGIN) &&
      (start + count >= view.total || visible.end <= start + count - MARGIN);
    if (isBuffered) return;
    show(Math.max(0, visible.start - BUFFER), visible.end - visible.start + 2 * BUFFER);
  }

  return (
    <div
      className="rows"
      onScroll={follow}
      ref={(node) => {
        element.current = node;
        ref.current = node;
      }}
    >
      <div style={{ height: view.total * ROW_HEIGHT }}>
        <div style={{ transform: `translateY(${view.start * ROW_HEIGHT}px)` }}>
          {view.ids.map((id) => (
            <Line
              id={id}
              key={id}
              rows={rows}
              select={select}
              selection={selection}
              slots={slots}
            />
          ))}
        </div>
      </div>
    </div>
  );
}

const Line = memo(function Line({
  id,
  rows,
  slots,
  selection,
  select,
}: {
  id: number;
  rows: Rows<Row>;
  slots: Slots;
  selection: Selection;
  select: (id: number) => void;
}) {
  const key = `text:${id}`;
  const row = useRow(rows, id);
  const slot = useSlot(slots, key);
  const isSelected = useIsSelected(selection, id);

  useEffect(() => () => void slots.commit(key), [slots, key]);

  if (!row) return null;
  return (
    <div className={`row ${row.kind}${isSelected ? " selected" : ""}`}>
      <span>{id}</span>
      <input
        aria-label={`row ${id}`}
        onBlur={() => slots.commit(key)}
        onChange={(event) => slots.input(key, event.target.value)}
        onFocus={() => select(id)}
        onKeyDown={(event) => {
          // WebKit reports the Enter that ends an IME composition only as keyCode 229.
          if (event.nativeEvent.isComposing || event.keyCode === 229) return;
          if (event.key === "Enter") void slots.commit(key);
        }}
        value={(slot?.value as string | undefined) ?? row.text}
      />
      {slot?.state === "rejected" && (
        <button onClick={() => slots.discard(key)} title={slot.reason} type="button">
          {slot.reason}（破棄）
        </button>
      )}
    </div>
  );
});

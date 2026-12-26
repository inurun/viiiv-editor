import { visibleRange, type Slots } from "@viiiv/ui-tree";
import { memo, useEffect, useRef, type Ref } from "react";

import type { Row } from "./ipc";
import type { Script } from "./useScript";
import { useSlot } from "./useSlot";

export const ROW_HEIGHT = 32;
const BUFFER = 50;
const MARGIN = 10;

export function RowList({
  script,
  slots,
  ref,
}: {
  script: Script;
  slots: Slots;
  ref: Ref<HTMLDivElement>;
}) {
  const { window, select, show, range, selected } = script;
  const element = useRef<HTMLDivElement | null>(null);

  function follow() {
    const list = element.current;
    if (!list) return;
    const visible = visibleRange(list.scrollTop, list.clientHeight, ROW_HEIGHT, window.total);
    const { start, count } = range.current;
    const isBuffered =
      (start === 0 || visible.start >= start + MARGIN) &&
      (start + count >= window.total || visible.end <= start + count - MARGIN);
    if (isBuffered) return;
    show(Math.max(0, visible.start - BUFFER), visible.end - visible.start + 2 * BUFFER);
  }

  return (
    <div
      className="rows"
      onScroll={follow}
      ref={(node) => {
        element.current = node;
        if (typeof ref === "function") ref(node);
        else if (ref) ref.current = node;
      }}
    >
      <div style={{ height: window.total * ROW_HEIGHT }}>
        <div style={{ transform: `translateY(${window.start * ROW_HEIGHT}px)` }}>
          {window.rows.map((row) => (
            <Line
              isSelected={selected?.id === row.id}
              key={row.id}
              row={row}
              select={select}
              slots={slots}
            />
          ))}
        </div>
      </div>
    </div>
  );
}

const Line = memo(function Line({
  row,
  slots,
  select,
  isSelected,
}: {
  row: Row;
  slots: Slots;
  select: (id: number) => void;
  isSelected: boolean;
}) {
  const key = `text:${row.id}`;
  const slot = useSlot(slots, key);

  useEffect(() => () => void slots.commit(key), [slots, key]);

  return (
    <div className={`row ${row.kind}${isSelected ? " selected" : ""}`}>
      <span>{row.id}</span>
      <input
        aria-label={`row ${row.id}`}
        onBlur={() => slots.commit(key)}
        onChange={(event) => slots.input(key, event.target.value)}
        onFocus={() => select(row.id)}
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

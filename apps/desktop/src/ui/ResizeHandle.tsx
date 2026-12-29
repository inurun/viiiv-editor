import { useRef, type KeyboardEvent, type PointerEvent } from "react";

const STEP = 16;

// Moves the edge through a CSS variable of the shell, so nothing renders again.
export function ResizeHandle({
  label,
  name,
  edge,
  min,
  max,
}: {
  label: string;
  name: `--${string}`;
  // The side of the pane that the handle is at.
  edge: "left" | "right" | "top";
  min: number;
  max: number;
}) {
  const start = useRef({ at: 0, size: 0 });
  const isRow = edge === "top";
  const sizeOf = (handle: HTMLElement) => {
    const box = handle.parentElement!.getBoundingClientRect();
    return isRow ? box.height : box.width;
  };
  const place = ({ clientX, clientY }: PointerEvent) => (isRow ? clientY : clientX);

  function resize(handle: HTMLElement, size: number) {
    const next = Math.round(Math.min(Math.max(size, min), max));
    handle.closest<HTMLElement>(".shell")!.style.setProperty(name, `${next}px`);
    handle.setAttribute("aria-valuenow", String(next));
  }

  function press(event: KeyboardEvent<HTMLElement>) {
    const [less, more] = isRow
      ? ["ArrowDown", "ArrowUp"]
      : edge === "left"
        ? ["ArrowRight", "ArrowLeft"]
        : ["ArrowLeft", "ArrowRight"];
    if (event.key !== less && event.key !== more) return;
    event.preventDefault();
    const handle = event.currentTarget;
    resize(handle, sizeOf(handle) + (event.key === more ? STEP : -STEP));
  }

  return (
    <div
      aria-label={label}
      aria-orientation={isRow ? "horizontal" : "vertical"}
      aria-valuemax={max}
      aria-valuemin={min}
      className={`handle ${edge}`}
      onKeyDown={press}
      onPointerDown={(event) => {
        event.currentTarget.setPointerCapture(event.pointerId);
        start.current = { at: place(event), size: sizeOf(event.currentTarget) };
      }}
      onPointerMove={(event) => {
        if (!event.currentTarget.hasPointerCapture(event.pointerId)) return;
        const moved = place(event) - start.current.at;
        const { size } = start.current;
        resize(event.currentTarget, edge === "right" ? size + moved : size - moved);
      }}
      role="separator"
      tabIndex={0}
    />
  );
}

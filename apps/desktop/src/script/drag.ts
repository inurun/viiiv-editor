import { isInPlace, TOP, type Moves, type Picks, type Workspace } from "@viiiv/client";

const THRESHOLD = 4;
// Near the edge of the list it scrolls, faster the nearer the pointer is.
const EDGE = 48;
const FASTEST = 24;
const CONTROLS = "input, button, a, select, textarea, label, canvas, [role=button], [role=group]";

function targetAt(list: HTMLElement, y: number, isAtStart: boolean) {
  const top = list.querySelector(".lines")!.getBoundingClientRect().top;
  let above: { after: number; line: number } | null = null;
  for (const entry of list.querySelectorAll<HTMLElement>("[data-row]")) {
    const bounds = entry.getBoundingClientRect();
    if (y < bounds.top + bounds.height / 2) {
      return above ?? (isAtStart ? { after: TOP, line: bounds.top - top } : null);
    }
    above = { after: Number(entry.dataset.row), line: bounds.bottom - top };
  }
  return above;
}

const swallow = (event: Event) => event.stopPropagation();

// Follows the pointer from where it was pressed. The returned function gives up.
export function drag(
  { target, clientX, clientY }: { target: Element; clientX: number; clientY: number },
  {
    list,
    moves,
    picks,
    rows,
    move,
  }: {
    list: HTMLElement;
    moves: Moves;
    picks: Picks;
    rows: Workspace["rows"];
    move: (ids: readonly number[], after: number) => Promise<void>;
  },
) {
  const control = target.closest(CONTROLS);
  const isHandle = target.closest(".avatar") !== null || !control || control.contains(list);
  const id = Number(target.closest<HTMLElement>("[data-row]")?.dataset.row ?? Number.NaN);
  if (!isHandle || Number.isNaN(id)) return () => {};

  const listening = new AbortController();
  const { signal } = listening;
  let ids: readonly number[] = [];
  let y = clientY;
  let frame = 0;
  let after: number | null = null;

  function aim() {
    const view = rows.view();
    const found = targetAt(list, y, view.start === 0);
    const isUseful = found !== null && !isInPlace(view, new Set(ids), found.after);
    after = isUseful ? found.after : null;
    moves.line.set(isUseful ? found.line : null);
  }

  function scroll() {
    const { top, bottom } = list.getBoundingClientRect();
    const past = Math.max(y - (bottom - EDGE), 0) - Math.max(top + EDGE - y, 0);
    if (past !== 0) {
      list.scrollTop += Math.max(-1, Math.min(1, past / EDGE)) * FASTEST;
      aim();
    }
    frame = requestAnimationFrame(scroll);
  }

  function stop() {
    listening.abort();
    cancelAnimationFrame(frame);
    moves.line.set(null);
    moves.set([]);
  }

  function follow(event: PointerEvent) {
    y = event.clientY;
    if (ids.length === 0) {
      if (Math.hypot(event.clientX - clientX, y - clientY) < THRESHOLD) return;
      ids = picks.has(id) ? picks.all() : [id];
      moves.set(ids);
      frame = requestAnimationFrame(scroll);
    }
    aim();
  }

  async function drop() {
    const place = after;
    if (ids.length === 0) return stop();
    listening.abort();
    cancelAnimationFrame(frame);
    // The button below the pointer was pressed to drag, not to pick.
    addEventListener("click", swallow, { capture: true, once: true });
    setTimeout(() => removeEventListener("click", swallow, { capture: true }));
    // They stay marked until they have moved.
    if (place !== null) await move(ids, place);
    stop();
  }

  addEventListener("pointermove", follow, { signal });
  addEventListener("pointerup", () => void drop(), { signal });
  addEventListener("pointercancel", stop, { signal });
  addEventListener("keydown", ({ key }) => key === "Escape" && stop(), { signal });
  return stop;
}

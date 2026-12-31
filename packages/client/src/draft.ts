import type { SlotValue } from "@viiiv/ui-tree";

import type { Kind, Row } from "./panel.ts";
import type { Rows, View } from "./rows.ts";
import { createValue } from "./value.ts";
import { TOP } from "./workspace.ts";

type Place = { id: number; index: number };
// The line follows the first of these, and the next one if that is gone. None of them means the end of the Script.
type Spot = { places: readonly Place[] };

// The speaker of the next line, if a person chose another one than the line before it has.
export type NextSpeaker = { plugin: string; slot: string; value: SlotValue };

type Added = { last: number; count: number };

const MAX_PLACES = 200;

// The line whose speaker the next one gets, as far as it is loaded.
export function modelOf(after: number | null, rows: Rows<Row>) {
  const { start, total, ids } = rows.view();
  const isLine = (id: number) => rows.get(id)?.kind === "line";
  if (after === TOP) return ids.find(isLine);
  // One that was added just now may not be here yet, and one that was selected may be far away.
  if (after !== null && !ids.includes(after)) return after;
  const isAtEnd = start + ids.length >= total;
  const at = after === null ? (isAtEnd ? ids.length - 1 : -1) : ids.indexOf(after);
  for (let near = at; near >= 0; near--) if (isLine(ids[near]!)) return ids[near];
  return undefined;
}

function above(id: number, { start, ids }: View): Place[] {
  const at = ids.indexOf(id);
  if (at < 0) return [{ id, index: start }];
  return Array.from({ length: Math.min(at + 1, MAX_PLACES) }, (_, back) => ({
    id: ids[at - back]!,
    index: start + at - back,
  }));
}

// The line that is being written and is not in the Script yet. It outlives the rows around it.
export function createDraft() {
  // The row that it follows, or `TOP`. Null at the end of the Script.
  const after = createValue<number | null>(null);
  const voice = createValue<NextSpeaker | null>(null);
  let spot: Spot = { places: [] };
  let turn: Promise<unknown> = Promise.resolve();

  const show = () => after.set(spot.places[0]?.id ?? null);

  function move(id: number | null, view: View) {
    const { start, total, ids } = view;
    const isLast = id === ids.at(-1) && start + ids.length >= total;
    if (id === TOP) spot = { places: total > 0 ? [{ id, index: -1 }] : [] };
    else spot = { places: id === null || isLast ? [] : above(id, view) };
    voice.set(null);
    show();
  }

  return {
    text: createValue(""),
    kind: createValue<Kind>("line"),
    voice,
    // Whether a person was in the form when it left the loaded rows.
    hasFocus: createValue(false),
    after,
    // Where the row that it follows was last.
    index: () => spot.places[0]?.index ?? null,
    move,
    all: () => spot.places.map(({ id }) => id).filter((id) => id !== TOP),
    subscribe: after.subscribe,
    leave(gone: ReadonlySet<number>) {
      spot.places = spot.places.filter(({ id }) => !gone.has(id));
      show();
    },
    // Puts lines where the form is now, each after what was put there before.
    // `insert` tells the last row and how many there are, or null if there is none.
    put(
      insert: (after: number | null) => Promise<Added | null>,
      view: () => View,
    ): Promise<number> {
      const own = spot;
      async function run() {
        const place = own.places[0];
        const added = await insert(place?.id ?? null);
        if (!added) return 0;
        const { last, count } = added;
        if (!place) return count;
        const next = { id: last, index: place.index + count };
        own.places = [next, ...own.places].slice(0, MAX_PLACES);
        if (own !== spot) return count;
        const { start, total, ids } = view();
        if (last === ids.at(-1) && start + ids.length >= total) spot = { places: [] };
        show();
        return count;
      }
      // The end stays the end, so nothing has to wait there.
      if (own.places.length === 0) return run();
      const next = turn.then(run);
      turn = next.catch(() => {});
      return next;
    },
  };
}

export type Draft = ReturnType<typeof createDraft>;

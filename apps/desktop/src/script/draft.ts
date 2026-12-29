import { createValue, type Kind, type View } from "@viiiv/client";

type Place = { id: number; index: number };
// The line follows the first of these, and the next one if that is gone. None of them means the end of the Script.
type Spot = { places: readonly Place[] };

const MAX_PLACES = 200;

function above(id: number, { start, ids }: View): Place[] {
  const at = ids.indexOf(id);
  return Array.from({ length: Math.min(at + 1, MAX_PLACES) }, (_, back) => ({
    id: ids[at - back]!,
    index: start + at - back,
  }));
}

// The line that is being written and is not in the Script yet. It outlives the rows around it.
export function createDraft() {
  // The row that it follows. Null at the end of the Script.
  const after = createValue<number | null>(null);
  let spot: Spot = { places: [] };
  let turn: Promise<unknown> = Promise.resolve();

  const show = () => after.set(spot.places[0]?.id ?? null);

  function move(id: number | null, view: View) {
    const { start, total, ids } = view;
    const isLast = id === ids.at(-1) && start + ids.length >= total;
    spot = { places: id === null || isLast ? [] : above(id, view) };
    show();
  }

  return {
    text: createValue(""),
    kind: createValue<Kind>("line"),
    // Whether a person was in the form when it left the loaded rows.
    hasFocus: createValue(false),
    after,
    // Where the row that it follows was last.
    index: () => spot.places[0]?.index ?? null,
    move,
    all: () => spot.places.map(({ id }) => id),
    subscribe: after.subscribe,
    leave(gone: ReadonlySet<number>) {
      spot.places = spot.places.filter(({ id }) => !gone.has(id));
      show();
    },
    // Puts lines where the form is now, each after what was put there before. `insert` tells the last row.
    put(
      count: number,
      insert: (after: number | null) => Promise<number | null>,
      view: () => View,
    ): Promise<boolean> {
      const own = spot;
      async function run() {
        const place = own.places[0];
        const last = await insert(place?.id ?? null);
        if (last === null) return false;
        if (!place) return true;
        const next = { id: last, index: place.index + count };
        own.places = [next, ...own.places].slice(0, MAX_PLACES);
        if (own !== spot) return true;
        const { start, total, ids } = view();
        if (last === ids.at(-1) && start + ids.length >= total) move(null, view());
        else show();
        return true;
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

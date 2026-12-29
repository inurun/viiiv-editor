export type Holder = {
  all: () => readonly number[];
  subscribe: (listener: () => void) => () => void;
  // Hears which of its rows are not in the Script anymore.
  leave: (gone: ReadonlySet<number>) => void;
};

// The rows that the screen refers to wherever they are. Only the Host can tell a row that is gone from one that is not loaded.
export function createHeld(ask: () => void) {
  const holders = new Set<Holder>();
  let asked: ReadonlySet<number> = new Set();
  const all = () => new Set([...holders].flatMap((holder) => holder.all()));
  const hasNew = () => [...all()].some((id) => !asked.has(id));
  const changed = () => {
    if (hasNew()) ask();
  };

  return {
    hold(holder: Holder) {
      holders.add(holder);
      const stop = holder.subscribe(changed);
      changed();
      return () => {
        stop();
        holders.delete(holder);
      };
    },
    // Whether something is held that the Host was not asked about.
    hasNew,
    // What to ask the Host about with the next load.
    take() {
      asked = all();
      return [...asked];
    },
    // Goes ahead of the rows of the same load, so that the screen never refers to a missing one.
    leave(gone: readonly number[]) {
      if (gone.length === 0) return;
      const ids = new Set(gone);
      for (const holder of holders) holder.leave(ids);
    },
  };
}

export type Held = ReturnType<typeof createHeld>;

import { createListeners } from "@viiiv/ui-tree";

import { isSame } from "./same.ts";

export type Role = "owner" | "guest";

export const ROLES: Record<Role, string> = { guest: "Guest", owner: "Owner" };

// Somebody else who has the same Script open, and the row that they have selected.
export type Person = { id: number; name: string; role: Role; row: number | null };

// Whoever moves changes only the rows that they leave and reach.
export function createPeople() {
  let people: readonly Person[] = [];
  let rows = new Map<number, readonly Person[]>();
  const rowListeners = createListeners<number>();
  const listeners = createListeners<null>();

  return {
    get: (row: number) => rows.get(row),
    subscribe: rowListeners.subscribe,
    all: () => people,
    subscribeAll: (listener: () => void) => listeners.subscribe(null, listener),
    load(next: readonly Person[]) {
      if (isSame(people, next)) return;
      people = next;
      const previous = rows;
      const seated = next.flatMap((person) => (person.row === null ? [] : [person.row]));
      rows = new Map();
      for (const row of new Set([...previous.keys(), ...seated])) {
        const here = next.filter((person) => person.row === row);
        const before = previous.get(row) ?? [];
        const isUnchanged = isSame(before, here);
        if (here.length > 0) rows.set(row, isUnchanged ? before : here);
        if (!isUnchanged) rowListeners.notify(row);
      }
      listeners.notify(null);
    },
  };
}

export type People = ReturnType<typeof createPeople>;

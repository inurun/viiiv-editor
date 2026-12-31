import { useWords } from "@viiiv/i18n";
import type { Slots } from "@viiiv/ui-tree";
import { useCallback, useSyncExternalStore } from "react";

import { isConflict } from "./edits.ts";
import { panelIn, textSlot, type Surface } from "./panel.ts";
import type { Panels } from "./panels.ts";
import type { People } from "./people.ts";
import type { Rows, RowSource } from "./rows.ts";
import type { Selection } from "./selection.ts";
import type { Value } from "./value.ts";

export function useSlot(slots: Slots, key: string) {
  const subscribe = useCallback(
    (listener: () => void) => slots.subscribe(key, listener),
    [slots, key],
  );
  return useSyncExternalStore(subscribe, () => slots.get(key));
}

// Whether somebody else changed the text of the row while this person did.
export function useIsInConflict(slots: Slots, row: number) {
  const slot = useSlot(slots, textSlot(row));
  return slot?.state === "rejected" && isConflict(slot.reason);
}

export function useRow<R>(rows: RowSource<R>, id: number | null) {
  const subscribe = useCallback(
    (listener: () => void) => (id === null ? () => {} : rows.subscribe(id, listener)),
    [rows, id],
  );
  return useSyncExternalStore(subscribe, () => (id === null ? undefined : rows.get(id)));
}

export function useView<R extends { id: number }>(rows: Rows<R>) {
  return useSyncExternalStore(rows.subscribeView, rows.view);
}

// The panel of a surface for as long as the component is there. Without `row` it follows the selection.
export function usePanel(panels: Panels, surface: Surface, row?: number | null) {
  const subscribe = useCallback(
    (listener: () => void) => panels.subscribe({ surface, row }, listener),
    [panels, surface, row],
  );
  const t = useWords();
  const panel = useSyncExternalStore(subscribe, () => panels.get({ surface, row }));
  return panel && panelIn(t, panel);
}

export function usePeople(people: People) {
  return useSyncExternalStore(people.subscribeAll, people.all);
}

export function useValue<T>(value: Value<T>) {
  return useSyncExternalStore(value.subscribe, value.get);
}

export function useSelected(selection: Selection) {
  return useSyncExternalStore(selection.subscribe, selection.get);
}

export function useIsSelected(selection: Selection, id: number) {
  const subscribe = useCallback(
    (listener: () => void) => selection.subscribeRow(id, listener),
    [selection, id],
  );
  return useSyncExternalStore(subscribe, () => selection.get() === id);
}

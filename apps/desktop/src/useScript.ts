import { createRows, createSelection, type Rows, type Selection } from "@viiiv/client";
import { createSlots, type Slots } from "@viiiv/ui-tree";
import { useCallback, useRef, useState, type RefObject } from "react";

import { ipc, type Row } from "./ipc";
import { tracer } from "./trace";

export type Session = {
  generation: number;
  slots: Slots;
  rows: Rows<Row>;
  selection: Selection;
};

// Outside the hook because React Compiler skips functions that contain try/finally.
// The flag is cleared in the same tick as the last check, so no reload request is lost.
async function drain(
  isStale: RefObject<boolean>,
  loading: RefObject<Promise<void> | null>,
  load: () => Promise<void>,
) {
  try {
    while (isStale.current) {
      isStale.current = false;
      await load();
    }
  } finally {
    loading.current = null;
  }
}

export function useScript() {
  const [error, setError] = useState("");
  const [opened, setOpened] = useState<Session | null>(null);
  const session = useRef<Session | null>(null);
  const range = useRef({ start: 0, count: 100 });
  const loading = useRef<Promise<void> | null>(null);
  const isStale = useRef(false);

  const reload = useCallback(() => {
    isStale.current = true;
    if (!loading.current) {
      loading.current = drain(isStale, loading, async () => {
        const current = session.current;
        if (!current) return;
        const { start, count } = range.current;
        const id = current.selection.get();
        const [window, row] = await Promise.all([
          ipc.window(start, count),
          id === null ? null : ipc.row(id),
        ]);
        current.rows.load(window, id === null ? undefined : { id, row });
      });
    }
    return loading.current;
  }, []);

  const run = useCallback(
    async (action: () => Promise<unknown>) => {
      try {
        setError("");
        await action();
        await reload();
      } catch (reason) {
        setError(String(reason));
      }
    },
    [reload],
  );

  const createOwnSlots = () => {
    const writer = ipc.writer();
    const own = createSlots(async (key, value) => {
      const [field, id] = key.split(":") as [string, string];
      if (field === "text") await writer.setText(Number(id), value as string);
      else if (value === null) await writer.unsetExt(Number(id), field);
      else await writer.setExt(Number(id), field, value);
      // The write is committed, so a failed reload must not mark the slot as rejected.
      await reload().catch((reason) => setError(String(reason)));
    });
    return tracer?.slots(own) ?? own;
  };

  const open = (dir: string) =>
    run(async () => {
      await ipc.openScript(dir);
      range.current = { start: 0, count: 100 };
      session.current = {
        generation: (session.current?.generation ?? 0) + 1,
        slots: createOwnSlots(),
        rows: createRows(),
        selection: createSelection(),
      };
      setOpened(session.current);
    });

  const show = useCallback(
    (start: number, count: number) => {
      range.current = { start, count };
      reload().catch((reason) => setError(String(reason)));
    },
    [reload],
  );

  const select = useCallback(
    (id: number) => {
      const selection = session.current?.selection;
      if (selection && selection.get() !== id) tracer?.frame("select");
      selection?.select(id);
      reload().catch((reason) => setError(String(reason)));
    },
    [reload],
  );

  return { error, opened, open, show, select, run, range };
}

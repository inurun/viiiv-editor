import { createSlots, type Slots } from "@viiiv/ui-tree";
import { useCallback, useRef, useState } from "react";

import { ipc, type Row, type Window } from "./ipc";

function reuse(previous: readonly Row[], next: Row[]) {
  const known = new Map(previous.map((row) => [row.id, row]));
  return next.map((row) => {
    const old = known.get(row.id);
    return old && JSON.stringify(old) === JSON.stringify(row) ? old : row;
  });
}

export type Script = ReturnType<typeof useScript>;

export function useScript() {
  const [window, setWindow] = useState<Window>({ start: 0, total: 0, rows: [] });
  const [selected, setSelected] = useState<Row | null>(null);
  const [error, setError] = useState("");
  const [opened, setOpened] = useState<{ generation: number; slots: Slots } | null>(null);
  const range = useRef({ start: 0, count: 100 });
  const selectedId = useRef<number | null>(null);
  const loading = useRef<Promise<void> | null>(null);
  const isStale = useRef(false);

  const reload = useCallback(() => {
    isStale.current = true;
    loading.current ??= (async () => {
      try {
        while (isStale.current) {
          isStale.current = false;
          const { start, count } = range.current;
          const id = selectedId.current;
          const [nextWindow, row] = await Promise.all([
            ipc.window(start, count),
            id === null ? null : ipc.row(id),
          ]);
          setWindow((previous) => ({ ...nextWindow, rows: reuse(previous.rows, nextWindow.rows) }));
          setSelected((previous) => row && reuse(previous ? [previous] : [], [row])[0]!);
        }
      } finally {
        loading.current = null;
      }
    })();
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
    return createSlots(async (key, value) => {
      const [field, id] = key.split(":") as [string, string];
      if (field === "text") await writer.setText(Number(id), value as string);
      else if (value === null) await writer.unsetExt(Number(id), field);
      else await writer.setExt(Number(id), field, value);
      // The write is committed, so a failed reload must not mark the slot as rejected.
      await reload().catch((reason) => setError(String(reason)));
    });
  };

  const open = (dir: string) =>
    run(async () => {
      await ipc.openScript(dir);
      range.current = { start: 0, count: 100 };
      selectedId.current = null;
      setOpened({ generation: (opened?.generation ?? 0) + 1, slots: createOwnSlots() });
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
      selectedId.current = id;
      reload().catch((reason) => setError(String(reason)));
    },
    [reload],
  );

  return { window, selected, error, opened, open, show, select, run, range };
}

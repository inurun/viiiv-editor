import { createSlots, type Slots } from "@viiiv/ui-tree";
import { useCallback, useRef, useState } from "react";

import { ipc, type Row, type Window } from "./ipc";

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
  const epoch = useRef(0);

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
          setWindow(nextWindow);
          setSelected(row);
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
    const owner = epoch.current;
    return createSlots(async (key, value) => {
      if (owner !== epoch.current) return;
      const [field, id] = key.split(":") as [string, string];
      if (field === "text") await ipc.setText(Number(id), value as string);
      else await ipc.setExt(Number(id), field, value);
      await reload();
    });
  };

  const open = (dir: string) =>
    run(async () => {
      epoch.current++;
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

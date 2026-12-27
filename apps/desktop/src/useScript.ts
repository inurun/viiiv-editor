import { useCallback, useRef, useState } from "react";

import { ipc } from "./ipc";
import { createSession, type Session } from "./session";

export function useScript() {
  const [error, setError] = useState("");
  const [opened, setOpened] = useState<Session | null>(null);
  const session = useRef<Session | null>(null);

  const run = useCallback(async (action: () => Promise<unknown>) => {
    try {
      setError("");
      await action();
      await session.current?.reload();
    } catch (reason) {
      setError(String(reason));
    }
  }, []);

  const open = (dir: string) =>
    run(async () => {
      await ipc.openScript(dir);
      const generation = (session.current?.generation ?? 0) + 1;
      const next = createSession(generation, (reason) => setError(String(reason)));
      session.current = next;
      setOpened(next);
      await ipc.watch(next.reloadPanel);
    });

  return { error, opened, open, run };
}

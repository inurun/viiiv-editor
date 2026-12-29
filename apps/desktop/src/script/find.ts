import { textSlot } from "@viiiv/client";
import { useState } from "react";

import { useAction } from "../action";
import type { Match } from "../ipc";
import type { Session } from "../session";

export type Jump = (match: Match) => void;

// What a person looks for, which the bar and the panel share.
export function useFind(session: Session | null, jump: Jump) {
  const [query, setQuery] = useState("");
  const [replacement, setReplacement] = useState("");
  const [found, setFound] = useState<{ query: string; matches: readonly Match[] } | null>(null);
  const [at, setAt] = useState(0);
  const { mutate, error, isPending } = useAction();
  const matches = found?.matches ?? null;

  async function search() {
    const next = (await session?.search(query)) ?? [];
    setFound({ query, matches: next });
    setAt((old) => Math.min(old, Math.max(next.length - 1, 0)));
    return next;
  }

  function step(by: number) {
    if (!matches || matches.length === 0) return;
    const next = (at + by + matches.length) % matches.length;
    setAt(next);
    jump(matches[next]!);
  }

  return {
    query,
    setQuery,
    replacement,
    setReplacement,
    // Null until something was looked for.
    matches,
    at,
    error,
    isPending,
    step,
    // The next one, or the first one of something new.
    next() {
      if (query === "") return;
      if (found?.query === query) return step(1);
      mutate(async () => {
        setAt(0);
        const [first] = await search();
        if (first) jump(first);
      });
    },
    find: () => mutate(search),
    replaceAll: () =>
      mutate(async () => {
        if (await session?.replace(query, replacement)) await search();
      }),
    replace: ({ id }: Match) =>
      mutate(async () => {
        if (!session) return;
        // Somebody may have changed the row since it was found.
        const now = (await session.search(query)).find((match) => match.id === id);
        if (now) {
          session.slots.input(textSlot(id), now.text.split(query).join(replacement));
          await session.slots.commit(textSlot(id));
        }
        await search();
      }),
  };
}

export type Find = ReturnType<typeof useFind>;

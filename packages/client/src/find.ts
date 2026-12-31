import { useState } from "react";

import { textSlot } from "./panel.ts";
import type { Match, Workspace } from "./workspace.ts";

export type Jump = (match: Pick<Match, "index" | "id">) => void;

// The Host tells no more than these.
const MAX_MATCHES = 100;

export const countMatches = (count: (value: number) => string, { length }: readonly Match[]) =>
  `${count(length)}${length >= MAX_MATCHES ? "+" : ""}`;

// What a person looks for, which everything that shows it shares.
export function useFind(
  workspace: Pick<Workspace, "search" | "replace" | "slots"> | null,
  jump: Jump,
  {
    run,
    error,
    isPending,
  }: {
    run: (action: () => Promise<unknown>) => void;
    error: unknown;
    isPending: boolean;
  },
) {
  const [query, setQuery] = useState("");
  const [replacement, setReplacement] = useState("");
  const [found, setFound] = useState<{ query: string; matches: readonly Match[] } | null>(null);
  const [at, setAt] = useState(0);
  const matches = found?.matches ?? null;

  async function search(wanted: string) {
    const next = (await workspace?.search(wanted)) ?? [];
    setFound({ query: wanted, matches: next });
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
    // What the matches are of. The person may have typed something else since.
    found: found?.query ?? "",
    // Whether the matches are of what is typed now.
    canReplace: query !== "" && found?.query === query && !isPending,
    at,
    error,
    isPending,
    step,
    // The next one, or the first one of something new.
    next() {
      if (query === "") return;
      if (found?.query === query) return step(1);
      run(async () => {
        setAt(0);
        const [first] = await search(query);
        if (first) jump(first);
      });
    },
    find: () => run(() => search(query)),
    replaceAll() {
      if (query === "") return;
      run(async () => {
        await workspace?.replace(query, replacement);
        // It may have been refused because of rows that have changed since they were found.
        await search(query);
      });
    },
    replace({ id }: Match) {
      if (!workspace || !found || query === "" || query !== found.query) return;
      const wanted = found.query;
      run(async () => {
        // Somebody may have changed the row since it was found.
        const now = (await workspace.search(wanted)).find((match) => match.id === id);
        if (now) {
          workspace.slots.input(textSlot(id), now.text.split(wanted).join(replacement));
          await workspace.slots.commit(textSlot(id));
        }
        await search(wanted);
      });
    },
  };
}

export type Find = ReturnType<typeof useFind>;

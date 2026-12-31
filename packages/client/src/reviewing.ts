import { englishOf } from "@viiiv/i18n";
import { rangeAround } from "@viiiv/ui-tree";
import { useEffect, useRef, useState } from "react";

import { useValue } from "./hooks.ts";
import type { NoteKind, NotesQuery } from "./notes.ts";
import type { Workspace } from "./workspace.ts";

const LOADED = { buffer: 30, margin: 10 };
const FIRST = { start: 0, count: 100 };

// The list of one kind of notes in the order of the Script. Only the part that is visible is loaded.
export function useNotesList({ notes, showNotes }: Workspace, kind: NoteKind) {
  // In English. Null for all of them.
  const [category, setCategory] = useState<string | null>(null);
  const asked = useRef<NotesQuery>({ kind, category, ...FIRST });
  const release = useRef(() => {});
  const loaded = useValue(notes);
  const isIts = loaded?.query.kind === kind && loaded.query.category === category;
  const page = isIts ? loaded : null;

  useEffect(() => {
    asked.current = { kind, category, ...FIRST };
    release.current = showNotes(asked.current);
    return () => release.current();
  }, [showNotes, kind, category]);

  // Nothing is left of a category once all of it was answered.
  if (page && category !== null && !page.categories.some((name) => englishOf(name) === category))
    setCategory(null);

  return {
    // Null until it is there.
    page,
    category,
    setCategory,
    // The list may have become shorter than where the person was.
    isPast: page !== null && page.total > 0 && page.notes.length === 0,
    // All that was there when the person saw the list, and nothing that came later.
    everything: page && { type: "all" as const, kind, category, last: page.last },
    // Loads what is around the visible part.
    follow(visible: { start: number; end: number }) {
      if (!page) return;
      const next = rangeAround(visible, asked.current, page.total, LOADED);
      if (!next) return;
      asked.current = { kind, category, ...next };
      release.current = showNotes(asked.current);
    },
  };
}

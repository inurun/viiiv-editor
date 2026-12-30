import {
  describeCheck,
  shortenStart,
  useValue,
  type NoteKind,
  type NotesList,
  type NotesQuery,
  type Workspace,
} from "@viiiv/client";
import { englishOf, useWords } from "@viiiv/i18n";
import { rangeAround, visibleRange } from "@viiiv/ui-tree";
import { useEffect, useEffectEvent, useRef, useState } from "react";

import { PluginPanels, useIsDeclared, usePluginsAt } from "../plugin/PluginPanels";
import { Button } from "../ui/Button";
import { EmptyState } from "../ui/Notice";
import { Select } from "../ui/Select";
import type { Jump } from "./find";
import { NoteButtons, NoteText } from "./Notes";

// The style sheet has the same height.
const NOTE_HEIGHT = 36;
const LOADED = { buffer: 30, margin: 10 };
const FIRST = { start: 0, count: 100 };
// What stands before the part that a note is about must not push it out of sight.
const MAX_BEFORE = 16;

const shorten = (before: string) => shortenStart(before, MAX_BEFORE);

type Props = {
  kind: NoteKind;
  workspace: Workspace;
  isOnline: boolean;
  jump: Jump;
  getPlugins: () => void;
};

// Everything of one kind in the order of the Script. Only the part that is visible is loaded.
export function NotesPanel({ kind, workspace, isOnline, jump, getPlugins }: Props) {
  const t = useWords();
  const { notes, showNotes, accept, dismiss } = workspace;
  const list = useRef<HTMLDivElement>(null);
  const [category, setCategory] = useState<string | null>(null);
  const asked = useRef<NotesQuery>({ kind, category, ...FIRST });
  const release = useRef(() => {});
  const loaded = useValue(notes);
  const isIts = loaded?.query.kind === kind && loaded.query.category === category;
  const page = isIts ? loaded : null;
  const canCheck = useIsDeclared("review-panel");
  const canGetPlugins = usePluginsAt("review-panel") !== null;

  function ask(range: { start: number; count: number }) {
    asked.current = { kind, category, ...range };
    release.current = showNotes(asked.current);
  }

  function choose(next: string | null) {
    setCategory(next);
    if (list.current) list.current.scrollTop = 0;
  }

  useEffect(() => {
    asked.current = { kind, category, ...FIRST };
    release.current = showNotes(asked.current);
    return () => release.current();
  }, [showNotes, kind, category]);

  function follow() {
    if (!list.current || !page) return;
    const { scrollTop, clientHeight } = list.current;
    const visible = visibleRange(scrollTop, clientHeight, NOTE_HEIGHT, page.total);
    const next = rangeAround(visible, asked.current, page.total, LOADED);
    if (next) ask(next);
  }

  // Nothing is left of a category once all of it was answered.
  if (page && category !== null && !page.categories.some((name) => englishOf(name) === category))
    setCategory(null);
  // The list may have become shorter than where the person was.
  const isPast = page !== null && page.total > 0 && page.notes.length === 0;
  const comeBack = useEffectEvent(follow);
  useEffect(() => {
    if (isPast) comeBack();
  }, [isPast]);

  const everything = page && { type: "all" as const, kind, category, last: page.last };
  return (
    <div className="review">
      <div className="notes" onScroll={follow} ref={list}>
        {page?.total === 0 && (
          <EmptyState title={kind === "issue" ? t.notes.noIssues : t.notes.noSuggestions}>
            {!canCheck && canGetPlugins && (
              <Button onClick={getPlugins}>{t.notes.getChecker}</Button>
            )}
          </EmptyState>
        )}
        {page && page.total > 0 && (
          <ul
            aria-label={kind === "issue" ? t.notes.issues : t.notes.suggestions}
            style={{ height: page.total * NOTE_HEIGHT, paddingTop: page.start * NOTE_HEIGHT }}
          >
            <Entries isOnline={isOnline} jump={jump} page={page} workspace={workspace} />
          </ul>
        )}
      </div>
      <footer>
        {canCheck && (
          <PluginPanels isOnline={isOnline} surface="review-panel" workspace={workspace} />
        )}
        <Checks isOnline={isOnline} workspace={workspace} />
        {everything && page.total > 0 && (
          <span className="end">
            {(page.categories.length > 1 || category !== null) && (
              <Select
                label={t.shop.category}
                none={t.notes.allCategories}
                onChange={choose}
                options={page.categories.map((name) => ({
                  value: englishOf(name),
                  label: t.say(name),
                }))}
                value={category}
              />
            )}
            <Button disabled={!isOnline} onClick={() => void dismiss(everything)}>
              {t.notes.dismissAll}
            </Button>
            {kind === "suggestion" && (
              <Button disabled={!isOnline} look="strong" onClick={() => void accept(everything)}>
                {t.notes.acceptAll}
              </Button>
            )}
          </span>
        )}
      </footer>
    </div>
  );
}

function Entries({
  page: { start, notes },
  workspace,
  isOnline,
  jump,
}: Pick<Props, "workspace" | "isOnline" | "jump"> & { page: NotesList }) {
  const t = useWords();
  return notes.map(({ index, row, text, note }, at) => (
    // By its place, so the focus goes on to the next one when a person answers this one.
    <li key={start + at}>
      <Button look="quiet" onClick={() => jump({ index, id: row })} title={t.say(note.message)}>
        <span className="time note">{index + 1}</span>
        {note.replacement === undefined ? (
          <NoteText note={note} shorten={shorten} text={text} />
        ) : (
          <span className="note">{text}</span>
        )}
        {note.replacement === undefined ? (
          <span className="note">{t.say(note.message)}</span>
        ) : (
          <NoteText note={note} shorten={shorten} text={text} />
        )}
      </Button>
      <NoteButtons isOnline={isOnline} note={note} row={row} workspace={workspace} />
    </li>
  ));
}

// How the last check of each plugin went.
function Checks({ workspace, isOnline }: Pick<Props, "workspace" | "isOnline">) {
  const t = useWords();
  const { checks } = useValue(workspace.review);
  return checks.map((check) => {
    const { status, skipped } = describeCheck(t, check);
    const isRunning = check.state === "running";
    return (
      <div className="check" key={check.plugin}>
        <span role={check.state === "failed" ? "alert" : "status"}>{status}</span>
        {isRunning && (
          <>
            <progress aria-label={t.say(check.title)} max={check.total} value={check.done} />
            <Button disabled={!isOnline} onClick={() => workspace.stopCheck(check.plugin)}>
              {t.stop}
            </Button>
          </>
        )}
        {skipped.map((reason) => (
          <span className="note" key={reason}>
            {reason}
          </span>
        ))}
      </div>
    );
  });
}

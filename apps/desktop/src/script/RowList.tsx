import { ArrowsClockwiseIcon } from "@phosphor-icons/react/dist/csr/ArrowsClockwise";
import { CheckIcon } from "@phosphor-icons/react/dist/csr/Check";
import { CircleNotchIcon } from "@phosphor-icons/react/dist/csr/CircleNotch";
import { PlusIcon } from "@phosphor-icons/react/dist/csr/Plus";
import {
  formatClock,
  textSlot,
  TOP,
  useIsSelected,
  usePanel,
  useRow,
  useSelected,
  useSlot,
  useValue,
  useView,
  type Kind,
  type Person,
  type Selection,
  type Time,
  type Value,
  type View,
  type Workspace,
} from "@viiiv/client";
import { useWords } from "@viiiv/i18n";
import { rangeAround, visibleRange } from "@viiiv/ui-tree";
import {
  memo,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
  type RefObject,
} from "react";

import { useKeysOf } from "../commands/dispatcher";
import { isComposing } from "../keys";
import { useIsHeard } from "../plugin/played";
import { PluginBody, useIsDeclared, usePluginsAt } from "../plugin/PluginPanels";
import { Rejection, ShortNames } from "../plugin/TreeView";
import { Button } from "../ui/Button";
import { ContextMenu } from "../ui/Menu";
import { Conflict, useIsInConflict } from "./Conflict";
import type { Draft } from "./draft";
import { DraftForm } from "./DraftForm";
import { Highlight } from "./Highlight";
import { LineForm } from "./LineForm";
import { NoteCard, NoteMarks } from "./Notes";
import { createMoves, drag, neighbour, useIsMoving, type Moves } from "./moves";
import { useIsPicked, usePicks, type Picks } from "./picks";

// The style sheet has the same heights.
export const ROW_HEIGHT = 50;
const FORM_HEIGHT = 86;
const LOADED = { buffer: 50, margin: 10 };

export type RowActions = {
  // Missing where the Script cannot be played.
  playFrom?: (id: number) => void;
  // Opens the form for a new row below this one.
  writeAfter: (id: number, kind: Kind) => void;
  writeBefore: (id: number, kind: Kind) => void;
  editStart: (id: number) => void;
  copy: (ids: readonly number[]) => void;
  duplicate: (ids: readonly number[]) => Promise<void>;
  merge: (ids: readonly number[]) => Promise<void>;
  move: (ids: readonly number[], after: number) => Promise<void>;
  // Past the row above or below.
  shift: (ids: readonly number[], by: -1 | 1) => Promise<void>;
  remove: (ids: readonly number[]) => Promise<void>;
  openDrawer: () => void;
  openSpeakers: () => void;
};

type ListProps = {
  workspace: Workspace;
  picks: Picks;
  actions: RowActions;
  isOnline: boolean;
  // The plugins that say who speaks. The same array in every render, which the rows count on.
  speakers: Speakers;
  // What to mark in the texts.
  wanted: Value<string>;
  // The row that is played.
  heard: Selection;
};

export function RowList({
  workspace,
  picks,
  actions,
  isOnline,
  speakers,
  wanted,
  heard,
  draft,
  form,
  onAdded,
  onScroll,
  ref,
}: ListProps & {
  draft: Draft;
  form: RefObject<HTMLInputElement | null>;
  onAdded: () => void;
  // Hears the index of the first row that is visible.
  onScroll: (index: number) => void;
  ref: RefObject<HTMLDivElement | null>;
}) {
  const t = useWords();
  const { rows } = workspace;
  const [moves] = useState(createMoves);
  const stopDrag = useRef(() => {});
  useEffect(() => () => stopDrag.current(), []);
  const view = useView(rows);
  const after = useValue(draft.after);
  const hasMarks = useIsDeclared("line-row");
  const selected = useIndex(view, useSelected(workspace.selection));
  const followed = useIndex(view, after);
  // A section is as high as ever while it is selected.
  const isTall = useRow(rows, selected.id)?.kind !== "section" && selected.index >= 0;

  const isDraftAbove =
    after === TOP ? view.start > 0 : followed.index >= 0 && followed.index < view.start;
  // The forms above the loaded rows still take their place.
  const above =
    (isTall && selected.index < view.start ? FORM_HEIGHT - ROW_HEIGHT : 0) +
    (isDraftAbove ? FORM_HEIGHT : 0);

  // The list comes back to where it was, since only these rows are loaded.
  useLayoutEffect(() => {
    const { start } = rows.view();
    if (ref.current && start > 0) ref.current.scrollTop = (start + LOADED.buffer) * ROW_HEIGHT;
  }, [rows, ref]);

  // The row that a person presses stays under the pointer as the form above it closes.
  const last = useRef({ index: -1, isTall: false });
  useLayoutEffect(() => {
    const before = last.current;
    last.current = { index: selected.index, isTall };
    if (!ref.current || !before.isTall || before.index < 0) return;
    if (selected.index > before.index) ref.current.scrollTop -= FORM_HEIGHT - ROW_HEIGHT;
  }, [selected.index, isTall, ref]);

  function follow() {
    const list = ref.current;
    if (!list) return;
    const visible = visibleRange(list.scrollTop, list.clientHeight, ROW_HEIGHT, view.total);
    onScroll(visible.start);
    const next = rangeAround(visible, workspace.range(), view.total, LOADED);
    if (next) workspace.show(next.start, next.count);
  }

  const lines = view.ids.map((id) => (
    <Line
      actions={actions}
      hasMarks={hasMarks}
      heard={heard}
      id={id}
      isOnline={isOnline}
      key={id}
      moves={moves}
      picks={picks}
      speakers={speakers}
      wanted={wanted}
      workspace={workspace}
    />
  ));
  const isAtEnd = view.start + view.ids.length >= view.total;
  const place =
    after === null
      ? isAtEnd
        ? view.ids.length
        : -1
      : after === TOP
        ? view.start === 0
          ? 0
          : -1
        : view.ids.indexOf(after) + 1 || -1;
  // One list, so the rows below the form stay the same elements as it moves.
  const shown =
    place >= 0
      ? [
          ...lines.slice(0, place),
          <DraftForm
            draft={draft}
            isOnline={isOnline}
            key="draft"
            onAdded={onAdded}
            openSpeakers={actions.openSpeakers}
            ref={form}
            speakers={speakers}
            workspace={workspace}
          />,
          ...lines.slice(place),
        ]
      : lines;

  return (
    <div
      aria-label={t.editor.script(view.total)}
      className="rows"
      onPointerDown={({ button, pointerType, target, clientX, clientY }) => {
        if (!isOnline || button !== 0 || pointerType === "touch" || !ref.current) return;
        const pressed = { target: target as Element, clientX, clientY };
        const { move } = actions;
        stopDrag.current();
        stopDrag.current = drag(pressed, { list: ref.current, moves, picks, rows, move });
      }}
      onScroll={follow}
      ref={ref}
      role="group"
    >
      <RowMenu actions={actions} isOnline={isOnline} picks={picks} rows={rows}>
        <div
          className="lines"
          style={{
            height: view.total * ROW_HEIGHT + FORM_HEIGHT + (isTall ? FORM_HEIGHT - ROW_HEIGHT : 0),
          }}
        >
          <div style={{ transform: `translateY(${view.start * ROW_HEIGHT + above}px)` }}>
            {isOnline && view.start === 0 && view.total > 0 && after !== TOP && (
              <InsertButton
                isTop
                label={t.editor.insertFirst}
                run={() => actions.writeBefore(view.ids[0]!, "line")}
              />
            )}
            {shown}
          </div>
          <DropLine moves={moves} />
        </div>
      </RowMenu>
    </div>
  );
}

function DropLine({ moves }: { moves: Moves }) {
  const top = useValue(moves.line);
  return top === null ? null : <div aria-hidden className="drop" style={{ top }} />;
}

// A place between two rows. The keyboard has Enter in the row above for the same.
const InsertButton = ({
  label,
  run,
  isTop = false,
}: {
  label: string;
  run: () => void;
  isTop?: boolean;
}) => (
  <button
    aria-label={label}
    className={`insert${isTop ? " top" : ""}`}
    onClick={run}
    tabIndex={-1}
    title={label}
    type="button"
  >
    <PlusIcon weight="bold" />
  </button>
);

export function useSpeakers(): Speakers {
  const plugins = usePluginsAt("speaker-picker");
  // The others only have voices.
  return useMemo(
    () => plugins?.flatMap(({ id, surfaces }) => (surfaces.includes("line-form") ? [id] : [])),
    [plugins],
  );
}

// Where a row is in the Script, or was when it was loaded last. -1 if it never was.
function useIndex({ start, ids }: View, id: number | null) {
  const [known, setKnown] = useState<{ id: number | null; index: number }>({ id: null, index: -1 });
  const at = id === null ? -1 : ids.indexOf(id);
  const index = at >= 0 ? start + at : known.id === id ? known.index : -1;
  if (known.id !== id || known.index !== index) setKnown({ id, index });
  return { id, index };
}

function RowMenu({
  actions,
  picks,
  rows,
  isOnline,
  children,
}: Pick<ListProps, "actions" | "picks" | "isOnline"> & {
  rows: Workspace["rows"];
  children: ReactNode;
}) {
  const t = useWords();
  const [row, setRow] = useState<number | null>(null);
  const picked = usePicks(picks);
  // The menu of a picked row is about all of them.
  const chosen = row === null ? [] : picks.has(row) ? picked : [row];
  const isDisabled = !isOnline || row === null;
  const above = neighbour(rows.view(), chosen, -1);
  const below = neighbour(rows.view(), chosen, 1);
  const canMerge = chosen.length > 1 && chosen.every((id) => rows.get(id)?.kind !== "section");
  const isOne = chosen.length === 1;
  const { playFrom } = actions;
  const keys = {
    play: useKeysOf("editor.playFromHere"),
    copy: useKeysOf("editor.copyLines"),
    duplicate: useKeysOf("editor.duplicateLines"),
    merge: useKeysOf("editor.mergeLines"),
    up: useKeysOf("editor.moveLinesUp"),
    down: useKeysOf("editor.moveLinesDown"),
    above: useKeysOf("editor.insertLineAbove"),
    below: useKeysOf("editor.insertLineBelow"),
    section: useKeysOf("editor.insertSectionAbove"),
    remove: useKeysOf("editor.deleteLines"),
  };
  const on = (run: (id: number) => void) => () => row !== null && run(row);
  return (
    <ContextMenu
      items={[
        ...(playFrom
          ? [
              {
                label: t.commands["editor.playFromHere"],
                keys: keys.play,
                isDisabled,
                run: on(playFrom),
              },
            ]
          : []),
        {
          label: t.copy,
          keys: keys.copy,
          isDisabled: row === null,
          run: () => actions.copy(chosen),
        },
        {
          label: t.commands["editor.duplicateLines"],
          keys: keys.duplicate,
          isDisabled,
          run: () => void actions.duplicate(chosen),
        },
        {
          label: t.editor.merge,
          keys: keys.merge,
          isDisabled: isDisabled || !canMerge,
          run: () => void actions.merge(chosen),
        },
        {
          label: t.commands["editor.moveLinesUp"],
          keys: keys.up,
          isDisabled: isDisabled || above === null,
          run: () => void actions.shift(chosen, -1),
        },
        {
          label: t.commands["editor.moveLinesDown"],
          keys: keys.down,
          isDisabled: isDisabled || below === null,
          run: () => void actions.shift(chosen, 1),
        },
        {
          label: t.commands["editor.insertLineAbove"],
          keys: keys.above,
          isDisabled,
          run: on((id) => actions.writeBefore(id, "line")),
        },
        {
          label: t.commands["editor.insertLineBelow"],
          keys: keys.below,
          isDisabled,
          run: on((id) => actions.writeAfter(id, "line")),
        },
        {
          label: t.commands["editor.insertSectionAbove"],
          keys: keys.section,
          isDisabled,
          run: on((id) => actions.writeBefore(id, "section")),
        },
        {
          label: isOne ? t.delete : t.editor.deleteLines(chosen.length),
          keys: keys.remove,
          isDisabled,
          run: () => void actions.remove(chosen),
        },
      ]}
      onOpen={({ target }) => {
        const found = (target as Element).closest<HTMLElement>("[data-row]");
        setRow(found ? Number(found.dataset.row) : null);
      }}
    >
      {children}
    </ContextMenu>
  );
}

export type Speakers = readonly string[] | undefined;

const Line = memo(function Line({
  id,
  workspace,
  picks,
  actions,
  isOnline,
  hasMarks,
  speakers,
  wanted,
  heard,
  moves,
}: ListProps & { id: number; hasMarks: boolean; moves: Moves }) {
  const t = useWords();
  const { rows, slots, selection, people, select } = workspace;
  const key = textSlot(id);
  const row = useRow(rows, id);
  const others = useRow(people, id);
  const slot = useSlot(slots, key);
  const isSelected = useIsSelected(selection, id);
  const isInConflict = useIsInConflict(workspace, id);
  const isMoving = useIsMoving(moves, id);
  const isHeard = useIsHeard(heard, id);

  useEffect(() => () => void slots.commit(key), [slots, key]);

  if (!row) return null;
  const isLine = row.kind === "line";
  const text = (slot?.value as string | undefined) ?? row.text;
  // They are about the text that the Host has.
  const notes = text === row.text ? row.notes : undefined;
  return (
    <div
      className={`entry ${row.kind}${isSelected ? " selected" : ""}${isMoving ? " moving" : ""}${isHeard ? " heard" : ""}`}
      data-row={id}
    >
      {(isLine || row.time?.startMs !== undefined) && (
        <button
          aria-label={t.editor.startOf(id)}
          className="start time note"
          disabled={!isOnline}
          onClick={() => actions.editStart(id)}
          tabIndex={-1}
          title={row.time?.startMs === undefined ? t.editor.setStart : t.editor.changeStart}
          type="button"
        >
          {row.time?.startMs === undefined ? "–:––" : formatClock(row.time.startMs)}
        </button>
      )}
      <Avatar id={id} picks={picks} workspace={workspace}>
        {isLine && hasMarks && speakers && (
          <ShortNames value>
            <Marks id={id} only={speakers} workspace={workspace} />
          </ShortNames>
        )}
      </Avatar>
      <span className="text">
        <input
          aria-label={t.editor.rowLabel(id)}
          data-editing={slot?.state === "editing" || undefined}
          onBlur={() => slots.commit(key)}
          onChange={(event) => slots.input(key, event.target.value)}
          // The menu of the system has what a person does to text.
          onContextMenu={(event) => event.stopPropagation()}
          onFocus={() => select(id)}
          onKeyDown={(event) => {
            if (isComposing(event) || event.key !== "Enter") return;
            // With a modifier it belongs to the shortcuts.
            if (event.metaKey || event.ctrlKey || event.altKey) return;
            void slots.commit(key);
            actions.writeAfter(id, "line");
          }}
          placeholder={t.editor[row.kind]}
          readOnly={!isOnline}
          value={text}
        />
        {notes && <NoteMarks notes={notes} text={text} />}
        <Highlight text={text} wanted={wanted} />
      </span>
      <div className="tail">
        {isInConflict ? (
          !isSelected && <Conflict row={row} workspace={workspace} />
        ) : (
          <Rejection slots={slots} slotKey={key} />
        )}
        {others?.map((person) => (
          <PresenceTag key={person.id} person={person} />
        ))}
        {hasMarks && <Marks except={speakers} id={id} workspace={workspace} />}
        {row.time && <Length time={row.time} />}
      </div>
      {isSelected &&
        isOnline &&
        (isInConflict ? (
          <Conflict row={row} workspace={workspace} />
        ) : (
          <LineForm actions={actions} row={row} speakers={speakers} workspace={workspace} />
        ))}
      {isSelected && isOnline && notes && (
        <NoteCard id={id} notes={notes} text={text} workspace={workspace} />
      )}
      {isOnline && (
        <InsertButton label={t.editor.insertBelow(id)} run={() => actions.writeAfter(id, "line")} />
      )}
    </div>
  );
});

function Length({ time: { startMs, endMs } }: { time: Time }) {
  const t = useWords();
  if (startMs === undefined || endMs === undefined) return null;
  return (
    <span className="time note">{t.time.seconds(((endMs - startMs) / 1_000).toFixed(1))}</span>
  );
}

// Who speaks, and what a person presses to mark the row.
function Avatar({
  id,
  picks,
  workspace: { rows, select },
  children,
}: {
  id: number;
  picks: Picks;
  workspace: Workspace;
  children: ReactNode;
}) {
  const t = useWords();
  const isPicked = useIsPicked(picks, id);
  return (
    <span className="avatar">
      {children}
      <button
        aria-label={t.editor.pick(id)}
        aria-pressed={isPicked}
        className="pick"
        onClick={(event) => {
          picks.press(id, event, rows.view().ids);
          // The form of a selected line has no such button, so that line could not be picked too.
          select(null);
        }}
        type="button"
      >
        {isPicked && <CheckIcon />}
      </button>
    </span>
  );
}

export const PresenceTag = ({ person, isShort }: { person: Person; isShort?: boolean }) => {
  const t = useWords();
  return (
    <span className="person" title={t.aside(person.name, t.roles[person.role])}>
      {isShort ? Array.from(person.name)[0] : person.name}
    </span>
  );
};

function Marks({
  id,
  only,
  except,
  workspace,
}: {
  id: number;
  only?: Speakers;
  except?: Speakers;
  workspace: Workspace;
}) {
  const panel = usePanel(workspace.panels, "line-row", id);
  return panel?.plugins
    .filter(({ plugin }) => (only?.includes(plugin) ?? true) && !except?.includes(plugin))
    .map((shown) => (
      <Mark key={shown.plugin} shown={shown} view={panel.view} workspace={workspace} />
    ));
}

// There is no room for a reason in a row, so it is in the title.
function Mark({ shown, view, workspace }: Parameters<typeof PluginBody>[0]) {
  const t = useWords();
  const audio = shown.tree?.find((node) => node.kind === "audio");
  const hasFailed = !shown.isBusy && shown.error !== null && audio !== undefined;
  return (
    <>
      {shown.isBusy && (
        <CircleNotchIcon aria-label={t.editor.working} className="spinner" role="img" />
      )}
      {hasFailed && (
        <Button
          className="failed"
          onClick={() => workspace.act(view, shown.plugin, audio.action)}
          title={t.editor.failedNote(t.why(shown.error))}
        >
          <ArrowsClockwiseIcon />
          {t.failed}
        </Button>
      )}
      {/* It stays, because it plays what a person waits for. */}
      <div hidden={shown.isBusy || hasFailed}>
        <PluginBody shown={shown} view={view} workspace={workspace} />
      </div>
    </>
  );
}

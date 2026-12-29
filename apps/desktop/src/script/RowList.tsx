import { CheckIcon } from "@phosphor-icons/react/dist/csr/Check";
import {
  formatTime,
  ROLES,
  textSlot,
  useIsSelected,
  usePanel,
  useRow,
  useSelected,
  useSlot,
  useValue,
  useView,
  type Kind,
  type Person,
  type Time,
  type View,
  type Workspace,
} from "@viiiv/client";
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

import { isComposing } from "../keys";
import { PluginBody, useIsDeclared, usePluginsAt } from "../plugin/PluginPanels";
import { Rejection, ShortNames } from "../plugin/TreeView";
import { ContextMenu } from "../ui/Menu";
import type { Draft } from "./draft";
import { DraftForm } from "./DraftForm";
import { LineForm } from "./LineForm";
import { useIsPicked, type Picks } from "./picks";

// The style sheet has the same heights.
export const ROW_HEIGHT = 50;
const FORM_HEIGHT = 86;
const LOADED = { buffer: 50, margin: 10 };

export type RowActions = {
  // Opens the form for a new row below this one.
  writeAfter: (id: number, kind: Kind) => void;
  remove: (ids: readonly number[]) => void;
  openDrawer: () => void;
  openSpeakers: () => void;
};

type ListProps = {
  workspace: Workspace;
  picks: Picks;
  actions: RowActions;
  isOnline: boolean;
};

export function RowList({
  workspace,
  picks,
  actions,
  isOnline,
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
  const { rows } = workspace;
  const view = useView(rows);
  const after = useValue(draft.after);
  const hasMarks = useIsDeclared("line-row");
  const speakers = useSpeakers();
  const selected = useIndex(view, useSelected(workspace.selection));
  const followed = useIndex(view, after);
  // A section is as high as ever while it is selected.
  const isTall = useRow(rows, selected.id)?.kind !== "section" && selected.index >= 0;

  // The forms above the loaded rows still take their place.
  const above =
    (isTall && selected.index < view.start ? FORM_HEIGHT - ROW_HEIGHT : 0) +
    (followed.index >= 0 && followed.index < view.start ? FORM_HEIGHT : 0);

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
      id={id}
      isOnline={isOnline}
      key={id}
      picks={picks}
      speakers={speakers}
      workspace={workspace}
    />
  ));
  const isAtEnd = view.start + view.ids.length >= view.total;
  const place = after === null ? (isAtEnd ? view.ids.length : -1) : view.ids.indexOf(after) + 1;
  // One list, so the rows below the form stay the same elements as it moves.
  const shown = (after === null ? isAtEnd : place > 0)
    ? [
        ...lines.slice(0, place),
        <DraftForm
          draft={draft}
          isOnline={isOnline}
          key="draft"
          onAdded={onAdded}
          ref={form}
          workspace={workspace}
        />,
        ...lines.slice(place),
      ]
    : lines;

  return (
    <div
      aria-label={`台本（${view.total} 行）`}
      className="rows"
      onScroll={follow}
      ref={ref}
      role="group"
    >
      <RowMenu actions={actions} isOnline={isOnline}>
        <div
          className="lines"
          style={{
            height: view.total * ROW_HEIGHT + FORM_HEIGHT + (isTall ? FORM_HEIGHT - ROW_HEIGHT : 0),
          }}
        >
          <div style={{ transform: `translateY(${view.start * ROW_HEIGHT + above}px)` }}>
            {shown}
          </div>
        </div>
      </RowMenu>
    </div>
  );
}

// The plugins that say who speaks. The array is the same in every render, which the rows count on.
function useSpeakers(): Speakers {
  const plugins = usePluginsAt("speaker-picker");
  return useMemo(() => plugins?.map(({ id }) => id), [plugins]);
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
  isOnline,
  children,
}: {
  actions: RowActions;
  isOnline: boolean;
  children: ReactNode;
}) {
  const [row, setRow] = useState<number | null>(null);
  const isDisabled = !isOnline || row === null;
  const on = (run: (id: number) => void) => () => row !== null && run(row);
  return (
    <ContextMenu
      items={[
        { label: "下に台詞を追加", isDisabled, run: on((id) => actions.writeAfter(id, "line")) },
        {
          label: "下に区切りを追加",
          isDisabled,
          run: on((id) => actions.writeAfter(id, "section")),
        },
        { label: "この行を削除", isDisabled, run: on((id) => actions.remove([id])) },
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

type Speakers = readonly string[] | undefined;

const Line = memo(function Line({
  id,
  workspace,
  picks,
  actions,
  isOnline,
  hasMarks,
  speakers,
}: ListProps & { id: number; hasMarks: boolean; speakers: Speakers }) {
  const { rows, slots, selection, people, select } = workspace;
  const key = textSlot(id);
  const row = useRow(rows, id);
  const others = useRow(people, id);
  const slot = useSlot(slots, key);
  const isSelected = useIsSelected(selection, id);

  useEffect(() => () => void slots.commit(key), [slots, key]);

  if (!row) return null;
  const isLine = row.kind === "line";
  return (
    <div className={`entry ${row.kind}${isSelected ? " selected" : ""}`} data-row={id}>
      {row.time?.startMs !== undefined && (
        <span className="time note">{formatTime(row.time.startMs)}</span>
      )}
      <Avatar id={id} picks={picks} rows={rows}>
        {isLine && hasMarks && speakers && (
          <ShortNames value>
            <Marks id={id} only={speakers} workspace={workspace} />
          </ShortNames>
        )}
      </Avatar>
      <input
        aria-label={`row ${id}`}
        data-editing={slot?.state === "editing" || undefined}
        onBlur={() => slots.commit(key)}
        onChange={(event) => slots.input(key, event.target.value)}
        // The menu of the system has what a person does to text.
        onContextMenu={(event) => event.stopPropagation()}
        onFocus={() => select(id)}
        onKeyDown={(event) => {
          if (isComposing(event) || event.key !== "Enter") return;
          void slots.commit(key);
          actions.writeAfter(id, "line");
        }}
        placeholder={isLine ? "台詞" : "区切りの名前"}
        readOnly={!isOnline}
        value={(slot?.value as string | undefined) ?? row.text}
      />
      <div className="tail">
        <Rejection slots={slots} slotKey={key} />
        {others?.map((person) => (
          <PresenceTag key={person.id} person={person} />
        ))}
        {hasMarks && <Marks except={speakers} id={id} workspace={workspace} />}
        {row.time && <Length time={row.time} />}
      </div>
      {isSelected && isOnline && (
        <LineForm actions={actions} row={row} speakers={speakers} workspace={workspace} />
      )}
    </div>
  );
});

const Length = ({ time: { startMs, endMs } }: { time: Time }) =>
  startMs === undefined || endMs === undefined ? null : (
    <span className="time note">{((endMs - startMs) / 1_000).toFixed(1)}s</span>
  );

// Who speaks, and what a person presses to mark the row.
function Avatar({
  id,
  picks,
  rows,
  children,
}: {
  id: number;
  picks: Picks;
  rows: Workspace["rows"];
  children: ReactNode;
}) {
  const isPicked = useIsPicked(picks, id);
  return (
    <span className="avatar">
      {children}
      <button
        aria-label={`row ${id} を選ぶ`}
        aria-pressed={isPicked}
        className="pick"
        onClick={(event) => picks.press(id, event, rows.view().ids)}
        type="button"
      >
        {isPicked && <CheckIcon />}
      </button>
    </span>
  );
}

export const PresenceTag = ({ person, isShort }: { person: Person; isShort?: boolean }) => (
  <span className="person" title={`${person.name}（${ROLES[person.role]}）`}>
    {isShort ? Array.from(person.name)[0] : person.name}
  </span>
);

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
      <PluginBody key={shown.plugin} shown={shown} view={panel.view} workspace={workspace} />
    ));
}

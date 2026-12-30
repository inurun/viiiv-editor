import { CaretDownIcon } from "@phosphor-icons/react/dist/csr/CaretDown";
import { CaretUpIcon } from "@phosphor-icons/react/dist/csr/CaretUp";
import {
  createSelection,
  createValue,
  textSlot,
  TOP,
  useSelected,
  useValue,
  type Kind,
  type Workspace,
} from "@viiiv/client";
import { currentWords, useWords } from "@viiiv/i18n";
import { useEffect, useEffectEvent, useMemo, useRef, useState, type RefObject } from "react";

import { isTextField, useCommands, type Run } from "../commands/dispatcher";
import { isBare, keysOf } from "../keys";
import { ManyPanels } from "../plugin/ManyPanels";
import { Played } from "../plugin/played";
import { PluginPanels, useIsDeclared } from "../plugin/PluginPanels";
import type { Voices } from "../ipc";
import type { Session } from "../session";
import { IconButton } from "../ui/Button";
import { Dialog } from "../ui/Dialog";
import { EmptyState } from "../ui/Notice";
import { ResizeHandle } from "../ui/ResizeHandle";
import { Tabs } from "../ui/Tabs";
import { tell } from "../ui/Toaster";
import { createDraft } from "./draft";
import { useFind, type Jump } from "./find";
import { FindBar, FindPanel } from "./FindPanel";
import { neighbour } from "./moves";
import { NotesPanel } from "./NotesPanel";
import { Outline } from "./Outline";
import { withPosition, type Playback } from "./playback";
import { PlaybackBar } from "./PlaybackBar";
import { createPicks, usePicks, type Picks } from "./picks";
import { ROW_HEIGHT, RowList, useSpeakers, type RowActions } from "./RowList";
import { AddSpeakers } from "./AddSpeakers";
import { SelectionBar } from "./SelectionBar";

// Nothing is played in the Script of another PC.
const NOTHING = createSelection();
const NO_VOICES = createValue<Voices | null>(null);

export type BottomTab = "timeline" | "issues" | "suggestions" | "find";

type Props = {
  workspace: Workspace;
  // Only a Script of this PC can be searched.
  session: Session | null;
  isOnline: boolean;
  hasInspector: boolean;
  // Null while the panel is closed.
  bottom: BottomTab | null;
  setBottom: (tab: BottomTab | null) => void;
  isFinding: boolean;
  setIsFinding: (isFinding: boolean) => void;
  getPlugins: () => void;
};

export function ScriptScreen(props: Props) {
  const t = useWords();
  const { workspace, session, isOnline, hasInspector, bottom, setBottom } = props;
  const { isFinding, setIsFinding, getPlugins } = props;
  const { rows, hold } = workspace;
  const list = useRef<HTMLDivElement>(null);
  const form = useRef<HTMLInputElement>(null);
  const [picks] = useState(createPicks);
  const [draft] = useState(createDraft);
  const [top] = useState(() => createValue(0));
  const [wanted] = useState(() => createValue(""));
  const [isAddingSpeakers, setIsAddingSpeakers] = useState(false);
  const [isDrawerOpen, setIsDrawerOpen] = useState(false);
  const speakers = useSpeakers();
  const canInspect = useIsDeclared("inspector");
  const { issues, suggestions } = useValue(workspace.review);

  const jump: Jump = ({ index, id }) => {
    if (list.current) list.current.scrollTop = index * ROW_HEIGHT;
    workspace.select(id);
  };
  const find = useFind(session, jump);
  const marked = isFinding || bottom === "find" ? find.found : "";
  useEffect(() => wanted.set(marked), [wanted, marked]);

  const reviewed = { workspace, isOnline, jump, getPlugins };

  // The form moves in the next render.
  const write = () =>
    requestAnimationFrame(() => {
      const after = draft.after.get();
      if (!list.current) return;
      if (after === null) list.current.scrollTop = list.current.scrollHeight;
      else if (!rows.view().ids.includes(after)) {
        list.current.scrollTop = after === TOP ? 0 : draft.index()! * ROW_HEIGHT;
      }
      if (form.current) form.current.focus();
      // It takes the focus once the rows around it are loaded.
      else draft.hasFocus.set(true);
    });

  const followDraft = useEffectEvent((gone: ReadonlySet<number>) => {
    const before = draft.after.get();
    draft.leave(gone);
    if (draft.after.get() !== before && draft.hasFocus.get()) write();
  });
  useEffect(() => {
    const releases = [hold({ ...draft, leave: followDraft }), hold(picks)];
    return () => releases.forEach((release) => release());
  }, [hold, draft, picks]);

  // The text that is being typed goes ahead of what is done to its row.
  const settle = (ids: readonly number[]) =>
    ids.forEach((id) => void workspace.slots.commit(textSlot(id)));

  function writeAt(id: number, kind: Kind) {
    draft.move(id, rows.view());
    draft.kind.set(kind);
    write();
  }

  const playback = session?.playback ?? null;
  useEffect(() => () => playback?.pause(), [playback]);
  useFollow(playback, list);

  const actions: RowActions = {
    ...(playback && { playFrom: playback.playFrom }),
    writeAfter: writeAt,
    writeBefore(id, kind) {
      const { start, ids } = rows.view();
      const at = ids.indexOf(id);
      const before = at === 0 && start === 0 ? TOP : ids[at - 1];
      if (before !== undefined) writeAt(before, kind);
    },
    editStart(id) {
      workspace.select(id);
      requestAnimationFrame(() =>
        list.current
          ?.querySelector<HTMLInputElement>(`[data-row="${id}"] [data-end="startMs"]`)
          ?.focus(),
      );
    },
    async copy(ids) {
      const texts = await workspace.texts(ids);
      if (!texts) return;
      try {
        await navigator.clipboard.writeText(texts.join("\n"));
      } catch (reason) {
        const words = currentWords();
        tell(words.somethingWrong, words.why(reason));
      }
    },
    async duplicate(ids) {
      settle(ids);
      await workspace.duplicate(ids);
    },
    async merge(ids) {
      settle(ids);
      if (await workspace.merge(ids)) picks.clear();
    },
    async move(ids, after) {
      settle(ids);
      await workspace.move(ids, after);
    },
    async shift(ids, by) {
      const after = neighbour(rows.view(), ids, by);
      if (after !== null) await actions.move(ids, after);
    },
    async remove(ids) {
      if (await workspace.remove(ids)) picks.leave(new Set(ids));
    },
    openDrawer: () => setIsDrawerOpen(true),
    openSpeakers: () => setIsAddingSpeakers(true),
  };

  const ownRow = ({ target }: KeyboardEvent) => {
    const row = target instanceof Element && target.closest<HTMLElement>("[data-row]");
    if (row) return Number(row.dataset.row);
    // Who writes elsewhere, such as in the search, means nothing here.
    return isTextField(target) ? null : workspace.selection.get();
  };
  // What a person has picked, or else the row where they are.
  function chosen(event: KeyboardEvent): readonly number[] {
    const own = ownRow(event);
    if (own === null && isTextField(event.target)) return [];
    return picks.all().length > 0 ? picks.all() : own === null ? [] : [own];
  }
  function onRows(event: KeyboardEvent, run: (ids: readonly number[]) => unknown) {
    const ids = chosen(event);
    if (!isOnline || ids.length === 0) return false;
    void run(ids);
    return true;
  }
  function onRow(event: KeyboardEvent, run: (id: number) => void) {
    const id = ownRow(event);
    if (!isOnline || id === null) return false;
    settle([id]);
    run(id);
    return true;
  }
  const runs: Record<string, Run> = {
    "editor.play"() {
      if (!playback || !isOnline) return false;
      if (playback.isPlaying.get()) playback.pause();
      else playback.play();
    },
    "editor.playFromHere"(event) {
      const id = ownRow(event);
      if (!playback || !isOnline || id === null) return false;
      playback.playFrom(id);
    },
    "editor.stop"() {
      if (!playback) return false;
      playback.stop();
    },
    "editor.updateVoices"() {
      if (!session || !isOnline) return false;
      void session.updateVoices();
    },
    "editor.insertLineBelow": (event) => onRow(event, (id) => actions.writeAfter(id, "line")),
    "editor.insertLineAbove": (event) => onRow(event, (id) => actions.writeBefore(id, "line")),
    "editor.insertSectionAbove": (event) =>
      onRow(event, (id) => actions.writeBefore(id, "section")),
    "editor.duplicateLines": (event) => onRows(event, (ids) => actions.duplicate(ids)),
    "editor.moveLinesUp": (event) => onRows(event, (ids) => actions.shift(ids, -1)),
    "editor.moveLinesDown": (event) => onRows(event, (ids) => actions.shift(ids, 1)),
    "editor.mergeLines"(event) {
      const picked = chosen(event);
      const canMerge = picked.length > 1 && picked.every((id) => rows.get(id)?.kind !== "section");
      if (!isOnline || !canMerge) return false;
      void actions.merge(picked);
    },
    // The rest is about text in a field or where some is marked.
    "editor.copyLines"({ target }) {
      const isAboutText = isTextField(target) || getSelection()?.isCollapsed === false;
      if (isAboutText || picks.all().length === 0) return false;
      actions.copy(picks.all());
    },
    "editor.deleteLines"(event) {
      const keys = keysOf(event);
      // One key alone is pressed by mistake too easily where nothing is picked.
      const ids = keys !== null && isBare(keys) ? picks.all() : chosen(event);
      if (!isOnline || ids.length === 0) return false;
      void actions.remove(ids);
    },
    "editor.clearSelection"() {
      if (picks.all().length === 0) return false;
      picks.clear();
    },
  };
  useCommands(({ id }) => runs[id]);

  return (
    <div className="script">
      <div className="writing">
        {isFinding && session && (
          <FindBar
            close={() => setIsFinding(false)}
            find={find}
            openPanel={() => {
              setIsFinding(false);
              setBottom("find");
            }}
          />
        )}
        <RowList
          actions={actions}
          draft={draft}
          form={form}
          heard={playback?.current ?? NOTHING}
          isOnline={isOnline}
          onAdded={write}
          onScroll={top.set}
          picks={picks}
          ref={list}
          speakers={speakers}
          wanted={wanted}
          workspace={workspace}
        />
        <Outline jump={jump} session={session} top={top} workspace={workspace} />
        <SelectionBar
          actions={actions}
          isOnline={isOnline}
          picks={picks}
          speakers={speakers}
          workspace={workspace}
        />
      </div>
      {hasInspector && canInspect && (
        <aside aria-label={t.header.inspector} className="inspector">
          <ResizeHandle
            edge="left"
            label={t.header.inspectorWidth}
            max={640}
            min={220}
            name="--inspector"
          />
          <Inspector isOnline={isOnline} picks={picks} workspace={workspace} />
        </aside>
      )}
      <section aria-label={t.editor.bottomPanel} className={`bottom${bottom ? "" : " closed"}`}>
        {bottom && (
          <ResizeHandle
            edge="top"
            label={t.editor.bottomPanelHeight}
            max={600}
            min={120}
            name="--bottom"
          />
        )}
        <Tabs
          end={
            <span className="end">
              {session && <PlaybackBar isOnline={isOnline} jump={jump} session={session} />}
              <IconButton
                label={bottom ? t.editor.closeBottomPanel : t.editor.openBottomPanel}
                onClick={() => setBottom(bottom ? null : "timeline")}
              >
                {bottom ? <CaretDownIcon /> : <CaretUpIcon />}
              </IconButton>
            </span>
          }
          label={t.editor.bottomPanel}
          onChange={(id) => setBottom(id as BottomTab)}
          tabs={[
            {
              id: "timeline",
              label: t.surfaces["bottom-panel"],
              content: <Timeline isOnline={isOnline} session={session} workspace={workspace} />,
            },
            {
              id: "issues",
              label: t.notes.issues,
              count: issues,
              content: <NotesPanel {...reviewed} kind="issue" />,
            },
            {
              id: "suggestions",
              label: t.notes.suggestions,
              count: suggestions,
              content: <NotesPanel {...reviewed} kind="suggestion" />,
            },
            ...(session
              ? [{ id: "find", label: t.find.find, content: <FindPanel find={find} jump={jump} /> }]
              : []),
          ]}
          value={bottom}
        />
      </section>
      <AddSpeakers
        close={() => setIsAddingSpeakers(false)}
        getPlugins={getPlugins}
        isOnline={isOnline}
        isOpen={isAddingSpeakers}
        workspace={workspace}
      />
      <Dialog
        isOpen={isDrawerOpen}
        onOpenChange={setIsDrawerOpen}
        shape="sheet"
        title={t.surfaces.drawer}
      >
        <PluginPanels isOnline={isOnline} surface="drawer" workspace={workspace} />
      </Dialog>
    </div>
  );
}

function Inspector({
  workspace,
  picks,
  isOnline,
}: {
  workspace: Workspace;
  picks: Picks;
  isOnline: boolean;
}) {
  const t = useWords();
  const selected = useSelected(workspace.selection);
  const picked = usePicks(picks);
  if (picked.length > 0) {
    return (
      <ManyPanels
        isOnline={isOnline}
        rows={picked}
        shape="accordion"
        surface="inspector"
        workspace={workspace}
      />
    );
  }
  if (selected === null) return <EmptyState title={t.editor.selectLine} />;
  return (
    <PluginPanels isOnline={isOnline} shape="accordion" surface="inspector" workspace={workspace} />
  );
}

function Timeline({
  workspace,
  session,
  isOnline,
}: {
  workspace: Workspace;
  session: Session | null;
  isOnline: boolean;
}) {
  const hasTracks = useIsDeclared("timeline-track");
  const lengthMs = useValue(session?.voices ?? NO_VOICES)?.lengthMs ?? 0;
  const played = useMemo(
    () => session && { playback: session.playback, lengthMs },
    [session, lengthMs],
  );
  const moved = useMemo(
    () =>
      session
        ? { ...workspace, slots: withPosition(workspace.slots, session.playback) }
        : workspace,
    [workspace, session],
  );
  const shown = { workspace: moved, isOnline, row: null };
  return (
    <Played value={played}>
      <PluginPanels {...shown} surface="bottom-panel" />
      {hasTracks && <PluginPanels {...shown} surface="timeline-track" />}
    </Played>
  );
}

// Keeps the row that is heard on the screen, unless the person looks or writes elsewhere.
function useFollow(playback: Playback | null, list: RefObject<HTMLDivElement | null>) {
  useEffect(() => {
    if (!playback) return undefined;
    let last: number | null = null;
    return playback.line.subscribe(() => {
      const [line, box] = [playback.line.get(), list.current];
      const isVisible = (index: number) => {
        const top = index * ROW_HEIGHT;
        return (
          box !== null &&
          top >= box.scrollTop &&
          top + ROW_HEIGHT <= box.scrollTop + box.clientHeight
        );
      };
      const isWithThem = last === null || isVisible(last);
      last = line?.index ?? null;
      if (!box || !line || isVisible(line.index) || !isWithThem) return;
      if (isTextField(document.activeElement) && box.contains(document.activeElement)) return;
      box.scrollTop = Math.max(0, (line.index - 1) * ROW_HEIGHT);
    });
  }, [playback, list]);
}

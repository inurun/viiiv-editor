import { CaretDownIcon } from "@phosphor-icons/react/dist/csr/CaretDown";
import { CaretUpIcon } from "@phosphor-icons/react/dist/csr/CaretUp";
import { createValue, SURFACES, useSelected, type Workspace } from "@viiiv/client";
import { useEffect, useEffectEvent, useRef, useState } from "react";

import { useAction } from "../action";
import { PluginPanels, useIsDeclared } from "../plugin/PluginPanels";
import type { Session } from "../session";
import { Button, CloseButton, IconButton } from "../ui/Button";
import { Dialog } from "../ui/Dialog";
import { EmptyState } from "../ui/Notice";
import { ResizeHandle } from "../ui/ResizeHandle";
import { Tabs } from "../ui/Tabs";
import { createDraft } from "./draft";
import { useFind, type Jump } from "./find";
import { FindBar, FindPanel } from "./FindPanel";
import { Outline } from "./Outline";
import { createPicks, usePicks, type Picks } from "./picks";
import { ROW_HEIGHT, RowList, type RowActions } from "./RowList";

export type BottomTab = "timeline" | "find";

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
  openSpeakers: () => void;
};

export function ScriptScreen(props: Props) {
  const { workspace, session, isOnline, hasInspector, bottom, setBottom } = props;
  const { isFinding, setIsFinding, openSpeakers } = props;
  const { rows, hold } = workspace;
  const list = useRef<HTMLDivElement>(null);
  const form = useRef<HTMLInputElement>(null);
  const [picks] = useState(createPicks);
  const [draft] = useState(createDraft);
  const [top] = useState(() => createValue(0));
  const [isDrawerOpen, setIsDrawerOpen] = useState(false);

  const jump: Jump = ({ index, id }) => {
    if (list.current) list.current.scrollTop = index * ROW_HEIGHT;
    workspace.select(id);
  };
  const find = useFind(session, jump);

  // The form moves in the next render.
  const write = () =>
    requestAnimationFrame(() => {
      const after = draft.after.get();
      if (!list.current) return;
      if (after === null) list.current.scrollTop = list.current.scrollHeight;
      else if (!rows.view().ids.includes(after)) {
        list.current.scrollTop = draft.index()! * ROW_HEIGHT;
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

  const actions: RowActions = {
    writeAfter(id, kind) {
      draft.move(id, rows.view());
      draft.kind.set(kind);
      write();
    },
    remove: (ids) => void workspace.remove(ids),
    openDrawer: () => setIsDrawerOpen(true),
    openSpeakers,
  };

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
          isOnline={isOnline}
          onAdded={write}
          onScroll={top.set}
          picks={picks}
          ref={list}
          workspace={workspace}
        />
        <Outline jump={jump} session={session} top={top} workspace={workspace} />
        <SelectionBar isOnline={isOnline} picks={picks} remove={workspace.remove} />
      </div>
      {hasInspector && (
        <aside aria-label="Inspector" className="inspector">
          <ResizeHandle edge="left" label="Inspector の幅" max={640} min={220} name="--inspector" />
          <Inspector isOnline={isOnline} workspace={workspace} />
        </aside>
      )}
      <section aria-label="下のパネル" className={`bottom${bottom ? "" : " closed"}`}>
        {bottom && (
          <ResizeHandle edge="top" label="下のパネルの高さ" max={600} min={120} name="--bottom" />
        )}
        <Tabs
          end={
            <IconButton
              label={bottom ? "下のパネルを閉じる" : "下のパネルを開く"}
              onClick={() => setBottom(bottom ? null : "timeline")}
            >
              {bottom ? <CaretDownIcon /> : <CaretUpIcon />}
            </IconButton>
          }
          label="下のパネル"
          onChange={(id) => setBottom(id as BottomTab)}
          tabs={[
            {
              id: "timeline",
              label: SURFACES["bottom-panel"],
              content: <Timeline isOnline={isOnline} workspace={workspace} />,
            },
            ...(session
              ? [{ id: "find", label: "検索", content: <FindPanel find={find} jump={jump} /> }]
              : []),
          ]}
          value={bottom}
        />
      </section>
      <Dialog
        isOpen={isDrawerOpen}
        onOpenChange={setIsDrawerOpen}
        shape="sheet"
        title={SURFACES.drawer}
      >
        <PluginPanels isOnline={isOnline} surface="drawer" workspace={workspace} />
      </Dialog>
    </div>
  );
}

function SelectionBar({
  picks,
  remove,
  isOnline,
}: {
  picks: Picks;
  remove: Workspace["remove"];
  isOnline: boolean;
}) {
  const picked = usePicks(picks);
  const { mutate, isPending } = useAction();
  if (picked.length === 0) return null;
  return (
    <div aria-label="選んだ行の操作" className="selection" role="toolbar">
      <strong>{picked.length} 行</strong>
      <span className="end">
        <Button
          disabled={!isOnline || isPending}
          look="quiet"
          onClick={() =>
            mutate(async () => {
              if (await remove(picked)) picks.leave(new Set(picked));
            })
          }
        >
          削除
        </Button>
        <CloseButton label="選択を解除" onClick={picks.clear} />
      </span>
    </div>
  );
}

function Inspector({ workspace, isOnline }: { workspace: Workspace; isOnline: boolean }) {
  const selected = useSelected(workspace.selection);
  if (selected === null) return <EmptyState title="行を選ぶと、ここで調整できます" />;
  return (
    <PluginPanels isOnline={isOnline} shape="accordion" surface="inspector" workspace={workspace} />
  );
}

function Timeline({ workspace, isOnline }: { workspace: Workspace; isOnline: boolean }) {
  const hasTracks = useIsDeclared("timeline-track");
  const shown = { workspace, isOnline, row: null };
  return (
    <>
      <PluginPanels {...shown} surface="bottom-panel" />
      {hasTracks && <PluginPanels {...shown} surface="timeline-track" />}
    </>
  );
}

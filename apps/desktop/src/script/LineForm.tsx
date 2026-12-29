import { DotsThreeIcon } from "@phosphor-icons/react/dist/csr/DotsThree";
import { PlusIcon } from "@phosphor-icons/react/dist/csr/Plus";
import {
  formatTime,
  SURFACES,
  timeSlot,
  usePanel,
  useSlot,
  type Row,
  type TimeEnd,
  type Workspace,
} from "@viiiv/client";
import { useEffect } from "react";

import { isComposing } from "../keys";
import { PluginPanels, useIsDeclared } from "../plugin/PluginPanels";
import { Rejection, ShortNames } from "../plugin/TreeView";
import { Button, IconButton } from "../ui/Button";
import { Menu } from "../ui/Menu";
import { Popover } from "../ui/Popover";
import type { RowActions } from "./RowList";

// What a person needs below the text while writing a line.
export function LineForm({
  row,
  speakers,
  workspace,
  actions,
}: {
  row: Row;
  // The plugins that say who speaks. Missing if this person is not told.
  speakers: readonly string[] | undefined;
  workspace: Workspace;
  actions: RowActions;
}) {
  const { id, kind } = row;
  const hasDrawer = useIsDeclared("drawer");
  const form = {
    workspace,
    isOnline: true,
    row: id,
    surface: "line-form",
    shape: "inline",
  } as const;
  return (
    <div className="controls">
      {kind === "line" && (
        <>
          {speakers && (
            <span className="speakers">
              <ShortNames value>
                <PluginPanels {...form} key={id} only={speakers} />
              </ShortNames>
            </span>
          )}
          <IconButton label="話者を追加" onClick={actions.openSpeakers}>
            <PlusIcon />
          </IconButton>
        </>
      )}
      <span className="end">
        {kind === "line" && (
          <>
            <span className="inline">
              <TimeField end="startMs" label="開始" row={row} workspace={workspace} />–
              <TimeField end="endMs" label="終了" row={row} workspace={workspace} />
            </span>
            <PluginPanels {...form} except={speakers} key={id} />
          </>
        )}
        <Suggestions id={id} workspace={workspace} />
        {hasDrawer && (
          <Button look="quiet" onClick={actions.openDrawer}>
            {SURFACES.drawer}
          </Button>
        )}
        <Menu
          items={[
            { label: "下に台詞を追加", run: () => actions.writeAfter(id, "line") },
            { label: "下に区切りを追加", run: () => actions.writeAfter(id, "section") },
            { label: "この行を削除", run: () => actions.remove([id]) },
          ]}
          trigger={
            <IconButton label="行の操作">
              <DotsThreeIcon />
            </IconButton>
          }
        />
      </span>
    </div>
  );
}

function TimeField({
  row,
  end,
  label,
  workspace: { slots },
}: {
  row: Row;
  end: TimeEnd;
  label: string;
  workspace: Workspace;
}) {
  const key = timeSlot(row.id, end);
  const slot = useSlot(slots, key);
  useEffect(() => () => void slots.commit(key), [slots, key]);
  return (
    <>
      <input
        aria-invalid={slot?.state === "rejected"}
        aria-label={label}
        className="input time"
        onBlur={() => void slots.commit(key)}
        onChange={(event) => slots.input(key, event.target.value)}
        onKeyDown={(event) => {
          if (event.key === "Enter" && !isComposing(event)) void slots.commit(key);
        }}
        placeholder={label}
        value={(slot?.value as string | undefined) ?? formatTime(row.time?.[end])}
      />
      <Rejection slots={slots} slotKey={key} />
    </>
  );
}

// What a plugin proposes for a line is taken or changed here, and nowhere by itself.
function Suggestions({ id, workspace }: { id: number; workspace: Workspace }) {
  const panel = usePanel(workspace.panels, "line-popover", id);
  // A plugin that has nothing to say returns an empty stack.
  const count = panel?.plugins.filter(
    ({ tree, error }) => error !== null || (tree?.length ?? 0) > 1,
  ).length;
  if (!count) return null;
  return (
    <Popover title="提案と指摘" trigger={<Button look="quiet">提案 {count}</Button>}>
      <PluginPanels isOnline row={id} surface="line-popover" workspace={workspace} />
    </Popover>
  );
}

import { DotsThreeIcon } from "@phosphor-icons/react/dist/csr/DotsThree";
import { PlusIcon } from "@phosphor-icons/react/dist/csr/Plus";
import {
  formatTime,
  timeSlot,
  usePanel,
  useSlot,
  type Row,
  type TimeEnd,
  type Workspace,
} from "@viiiv/client";
import { useWords } from "@viiiv/i18n";
import { useEffect } from "react";

import { useKeysOf } from "../commands/dispatcher";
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
  const t = useWords();
  const { id, kind } = row;
  const hasDrawer = useIsDeclared("drawer");
  const { playFrom } = actions;
  const keys = {
    play: useKeysOf("editor.playFromHere"),
    duplicate: useKeysOf("editor.duplicateLines"),
    up: useKeysOf("editor.moveLinesUp"),
    down: useKeysOf("editor.moveLinesDown"),
    above: useKeysOf("editor.insertLineAbove"),
    below: useKeysOf("editor.insertLineBelow"),
  };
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
          <IconButton label={t.cast.add} onClick={actions.openSpeakers}>
            <PlusIcon />
          </IconButton>
        </>
      )}
      <span className="end">
        {kind === "line" && (
          <>
            <span className="inline">
              <TimeField end="startMs" label={t.time.start} row={row} workspace={workspace} />–
              <TimeField end="endMs" label={t.time.end} row={row} workspace={workspace} />
            </span>
            <PluginPanels {...form} except={speakers} key={id} />
          </>
        )}
        <Proposals id={id} workspace={workspace} />
        {hasDrawer && (
          <Button look="quiet" onClick={actions.openDrawer}>
            {t.surfaces.drawer}
          </Button>
        )}
        <Menu
          items={[
            ...(playFrom
              ? [
                  {
                    label: t.commands["editor.playFromHere"],
                    keys: keys.play,
                    run: () => playFrom(id),
                  },
                ]
              : []),
            {
              label: t.commands["editor.duplicateLines"],
              keys: keys.duplicate,
              run: () => void actions.duplicate([id]),
            },
            {
              label: t.commands["editor.moveLinesUp"],
              keys: keys.up,
              run: () => void actions.shift([id], -1),
            },
            {
              label: t.commands["editor.moveLinesDown"],
              keys: keys.down,
              run: () => void actions.shift([id], 1),
            },
            {
              label: t.commands["editor.insertLineAbove"],
              keys: keys.above,
              run: () => actions.writeBefore(id, "line"),
            },
            {
              label: t.commands["editor.insertLineBelow"],
              keys: keys.below,
              run: () => actions.writeAfter(id, "line"),
            },
            { label: t.editor.addSectionBelow, run: () => actions.writeAfter(id, "section") },
            { label: t.delete, run: () => void actions.remove([id]) },
          ]}
          trigger={
            <IconButton label={t.editor.more}>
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
        data-end={end}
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
function Proposals({ id, workspace }: { id: number; workspace: Workspace }) {
  const t = useWords();
  const panel = usePanel(workspace.panels, "line-popover", id);
  // A plugin that has nothing to say returns an empty stack.
  const count = panel?.plugins.filter(
    ({ tree, error }) => error !== null || (tree?.length ?? 0) > 1,
  ).length;
  if (!count) return null;
  const title = t.surfaces["line-popover"];
  return (
    <Popover title={title} trigger={<Button look="quiet">{`${title} ${t.count(count)}`}</Button>}>
      <PluginPanels isOnline row={id} surface="line-popover" workspace={workspace} />
    </Popover>
  );
}

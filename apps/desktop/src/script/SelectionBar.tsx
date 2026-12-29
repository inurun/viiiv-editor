import { PlusIcon } from "@phosphor-icons/react/dist/csr/Plus";
import { formatClock, plural, useView, type Row, type Workspace } from "@viiiv/client";

import { useAction } from "../action";
import { ManyPanels } from "../plugin/ManyPanels";
import { ShortNames } from "../plugin/TreeView";
import { Button, CloseButton, IconButton } from "../ui/Button";
import { usePicks, type Picks } from "./picks";
import type { RowActions } from "./RowList";

// From the first start to the last end. Null if a row is not loaded or none has a time.
function rangeOf(rows: readonly (Row | undefined)[]) {
  if (rows.includes(undefined)) return null;
  const starts = rows.flatMap((row) => row?.time?.startMs ?? []);
  const ends = rows.flatMap((row) => row?.time?.endMs ?? []);
  if (starts.length === 0 || ends.length === 0) return null;
  const [start, end] = [Math.min(...starts), Math.max(...ends)];
  return end < start ? null : `${formatClock(start)} – ${formatClock(end)}`;
}

// What a person can do to all the rows that they have picked.
export function SelectionBar({
  picks,
  workspace,
  actions,
  speakers,
  isOnline,
}: {
  picks: Picks;
  workspace: Workspace;
  actions: RowActions;
  // The plugins that say who speaks. Missing if this person is not told.
  speakers: readonly string[] | undefined;
  isOnline: boolean;
}) {
  const picked = usePicks(picks);
  // The rows around may be loaded later than they were picked.
  useView(workspace.rows);
  const { mutate, isPending } = useAction();
  if (picked.length === 0) return null;
  const rows = picked.map(workspace.rows.get);
  const hasSections = rows.some((row) => row?.kind === "section");
  const range = rangeOf(rows);
  const isDisabled = !isOnline || isPending;
  const form = {
    workspace,
    isOnline,
    rows: picked,
    surface: "line-form",
    shape: "inline",
  } as const;
  return (
    <div aria-label="Selection" className="selection" role="toolbar">
      <div className="inline">
        <strong>{plural(picked.length, hasSections ? "row" : "line")}</strong>
        {range && <span className="time note">{range}</span>}
        <span className="end">
          <Button look="quiet" onClick={() => actions.copy(picked)}>
            Copy
          </Button>
          <Button
            disabled={isDisabled}
            look="quiet"
            onClick={() => mutate(() => actions.duplicate(picked))}
          >
            Duplicate
          </Button>
          <Button
            disabled={isDisabled || picked.length < 2 || hasSections}
            look="quiet"
            onClick={() => mutate(() => actions.merge(picked))}
          >
            Merge
          </Button>
          <Button
            disabled={isDisabled}
            look="quiet"
            onClick={() => mutate(() => actions.remove(picked))}
          >
            Delete
          </Button>
          <CloseButton label="Clear selection" onClick={picks.clear} />
        </span>
      </div>
      <div className="controls">
        {speakers && (
          <span className="speakers">
            <ShortNames value>
              <ManyPanels {...form} only={speakers} />
            </ShortNames>
          </span>
        )}
        <IconButton label="Add speaker" onClick={actions.openSpeakers}>
          <PlusIcon />
        </IconButton>
        <span className="end">
          <ManyPanels {...form} except={speakers} />
        </span>
      </div>
    </div>
  );
}

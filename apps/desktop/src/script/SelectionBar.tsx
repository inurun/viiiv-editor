import { PlusIcon } from "@phosphor-icons/react/dist/csr/Plus";
import {
  canMerge,
  describeRange,
  usePicks,
  useView,
  type Picks,
  type Workspace,
} from "@viiiv/client";
import { useWords } from "@viiiv/i18n";

import { useAction } from "../action";
import { ManyPanels } from "../plugin/ManyPanels";
import { ShortNames } from "../plugin/TreeView";
import { Button, CloseButton, IconButton } from "../ui/Button";
import type { RowActions } from "./RowList";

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
  const t = useWords();
  const picked = usePicks(picks);
  // The rows around may be loaded later than they were picked.
  useView(workspace.rows);
  const { mutate, isPending } = useAction();
  if (picked.length === 0) return null;
  const rows = picked.map(workspace.rows.get);
  const hasSections = rows.some((row) => row?.kind === "section");
  const range = describeRange(rows);
  const isDisabled = !isOnline || isPending;
  const form = {
    workspace,
    isOnline,
    rows: picked,
    surface: "line-form",
    shape: "inline",
  } as const;
  return (
    <div aria-label={t.editor.selection} className="selection" role="toolbar">
      <div className="inline">
        <strong>{hasSections ? t.rows(picked.length) : t.lines(picked.length)}</strong>
        {range && <span className="time note">{range}</span>}
        <span className="end">
          <Button look="quiet" onClick={() => actions.copy(picked)}>
            {t.copy}
          </Button>
          <Button
            disabled={isDisabled}
            look="quiet"
            onClick={() => mutate(() => actions.duplicate(picked))}
          >
            {t.commands["editor.duplicateLines"]}
          </Button>
          <Button
            disabled={isDisabled || !canMerge(rows)}
            look="quiet"
            onClick={() => mutate(() => actions.merge(picked))}
          >
            {t.editor.merge}
          </Button>
          <Button
            disabled={isDisabled}
            look="quiet"
            onClick={() => mutate(() => actions.remove(picked))}
          >
            {t.delete}
          </Button>
          <CloseButton label={t.commands["editor.clearSelection"]} onClick={picks.clear} />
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
        <IconButton label={t.cast.add} onClick={actions.openSpeakers}>
          <PlusIcon />
        </IconButton>
        <span className="end">
          <ManyPanels {...form} except={speakers} />
        </span>
      </div>
    </div>
  );
}

import { PlusIcon } from "@phosphor-icons/react/dist/csr/Plus";
import { usePanel, type Workspace } from "@viiiv/client";
import { useWords } from "@viiiv/i18n";
import { useState } from "react";

import type { Session } from "../session";
import { PluginPanels, usePluginNames, usePluginsAt } from "../plugin/PluginPanels";
import { Button } from "../ui/Button";
import { EmptyState } from "../ui/Notice";
import { ResizeHandle } from "../ui/ResizeHandle";
import { ExportStatus } from "./ExportStatus";

const TARGET = { surface: "export-target", row: null } as const;

// What the Script can become, and beside it how.
export function ExportScreen({
  workspace,
  session,
  isOnline,
  getPlugins,
}: {
  workspace: Workspace;
  session: Session | null;
  isOnline: boolean;
  getPlugins: () => void;
}) {
  const t = useWords();
  const panel = usePanel(workspace.panels, "export-target", null);
  const names = usePluginNames();
  const known = usePluginsAt("export-target");
  const [chosen, setChosen] = useState<string | null>(null);
  const targets = panel?.plugins.map(({ plugin }) => plugin) ?? [];
  const shown = targets.find((id) => id === chosen) ?? targets[0];
  const last = panel?.plugins.find(({ plugin }) => plugin === shown)?.export;
  return (
    <div className="script">
      <div className="page narrow">
        <ul aria-label={t.surfaces["export-target"]} className="targets">
          {targets.map((id) => (
            <li key={id}>
              <Button
                aria-current={id === shown ? "true" : undefined}
                look="quiet"
                onClick={() => setChosen(id)}
              >
                {names.get(id) ?? id}
                <span className="note">
                  {t.say(known?.find((it) => it.id === id)?.description ?? "")}
                </span>
              </Button>
            </li>
          ))}
        </ul>
        {panel && targets.length === 0 && <EmptyState title={t.exportPage.noPlugins} />}
        {known && (
          <Button look="quiet" onClick={getPlugins}>
            <PlusIcon />
            {t.plugin.get}
          </Button>
        )}
      </div>
      {shown && (
        <aside aria-label={t.exportPage.options} className="inspector">
          <ResizeHandle
            edge="left"
            label={t.exportPage.optionsWidth}
            max={640}
            min={220}
            name="--inspector"
          />
          <div className="pane">
            <h2>{names.get(shown) ?? shown}</h2>
            <PluginPanels
              isOnline={isOnline}
              only={[shown]}
              row={null}
              shape="bare"
              surface="export-target"
              workspace={workspace}
            />
            {last && (
              <ExportStatus
                isHere={session !== null}
                isOnline={isOnline}
                retry={(action) => workspace.act(TARGET, shown, action)}
                shown={last}
              />
            )}
          </div>
        </aside>
      )}
    </div>
  );
}

import { PlusIcon } from "@phosphor-icons/react/dist/csr/Plus";
import { SURFACES, usePanel, type Workspace } from "@viiiv/client";
import { useState } from "react";

import { PluginPanels, usePluginNames, usePluginsAt } from "../plugin/PluginPanels";
import { Button } from "../ui/Button";
import { EmptyState } from "../ui/Notice";
import { ResizeHandle } from "../ui/ResizeHandle";

// What the Script can become, and beside it how.
export function ExportScreen({
  workspace,
  isOnline,
  getPlugins,
}: {
  workspace: Workspace;
  isOnline: boolean;
  getPlugins: () => void;
}) {
  const panel = usePanel(workspace.panels, "export-target", null);
  const names = usePluginNames();
  const known = usePluginsAt("export-target");
  const [chosen, setChosen] = useState<string | null>(null);
  const targets = panel?.plugins.map(({ plugin }) => plugin) ?? [];
  const shown = targets.find((id) => id === chosen) ?? targets[0];
  return (
    <div className="script">
      <div className="page narrow">
        <ul aria-label={SURFACES["export-target"]} className="targets">
          {targets.map((id) => (
            <li key={id}>
              <Button
                aria-current={id === shown ? "true" : undefined}
                look="quiet"
                onClick={() => setChosen(id)}
              >
                {names.get(id) ?? id}
                <span className="note">{known?.find((it) => it.id === id)?.description}</span>
              </Button>
            </li>
          ))}
        </ul>
        {panel && targets.length === 0 && <EmptyState title="No Plugins to export with" />}
        {known && (
          <Button look="quiet" onClick={getPlugins}>
            <PlusIcon />
            Get Plugins
          </Button>
        )}
      </div>
      {shown && (
        <aside aria-label="Export options" className="inspector">
          <ResizeHandle edge="left" label="Options width" max={640} min={220} name="--inspector" />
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
          </div>
        </aside>
      )}
    </div>
  );
}

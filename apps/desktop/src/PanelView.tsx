import {
  scoped,
  useSelected,
  useValue,
  type Plugin,
  type PluginPanel,
  type Workspace,
} from "@viiiv/client";
import { buildTree } from "@viiiv/ui-tree";
import { useMemo, useState } from "react";

import { useHost } from "./host";
import { play } from "./player";
import { Approval } from "./StoreView";
import { TreeView } from "./TreeView";

export function PanelView({ workspace, isOnline }: { workspace: Workspace; isOnline: boolean }) {
  const panel = useValue(workspace.panel);
  const selected = useSelected(workspace.selection);
  const plugins = useValue(useHost().store)?.plugins ?? [];
  if (!panel) return null;
  const { row } = panel;
  return (
    <div
      aria-label="選択中の行"
      className="panel"
      inert={!isOnline || row.id !== selected}
      role="group"
    >
      <p>
        {row.id}: {row.text}
      </p>
      {panel.plugins.map((shown) => (
        <OnePlugin
          key={`${row.id}:${shown.plugin}`}
          plugin={plugins.find(({ id }) => id === shown.plugin)}
          row={row.id}
          shown={shown}
          workspace={workspace}
        />
      ))}
    </div>
  );
}

function OnePlugin({
  row,
  shown,
  plugin,
  workspace,
}: {
  row: number;
  shown: PluginPanel;
  plugin: Plugin | undefined;
  workspace: Workspace;
}) {
  const { store, manager } = useHost();
  const isManager = useValue(store) !== null;
  const { plugin: id, tree: nodes, error, isBusy, isStopped } = shown;
  const [playError, setPlayError] = useState("");
  const tree = useMemo(() => nodes && buildTree(scoped(row, id, nodes)), [row, id, nodes]);
  const message = error ?? playError;

  return (
    <section aria-busy={isBusy}>
      <h2>
        {id}
        {isBusy && "（処理中）"}
      </h2>
      {plugin && <Approval plugin={plugin} />}
      {tree && (
        <TreeView
          act={(action) => workspace.act(row, id, action)}
          play={(artifact) => {
            setPlayError("");
            play(() => workspace.artifact(id, artifact), artifact).catch((reason) =>
              setPlayError(String(reason)),
            );
          }}
          slots={workspace.slots}
          tree={tree}
        />
      )}
      {message && <p role="alert">{message}</p>}
      {isStopped && isManager && (
        <button onClick={() => void manager.reload(id).catch(() => {})} type="button">
          Plugin を読み込み直す
        </button>
      )}
    </section>
  );
}

import {
  isSameView,
  scoped,
  SURFACES,
  surfacesFor,
  useSelected,
  useValue,
  type Plugin,
  type PluginPanel,
  type SurfaceView,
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
  const surface = useValue(workspace.surface);
  // A guest gets none.
  const store = useValue(useHost().store);
  const surfaces = surfacesFor(store !== null);
  return (
    <>
      <nav aria-label="パネルの表示" className="surfaces">
        {surfaces.map((name) => (
          <button
            aria-pressed={name === surface}
            key={name}
            onClick={() => workspace.look(name)}
            type="button"
          >
            {SURFACES[name]}
          </button>
        ))}
      </nav>
      {panel && surfaces.includes(panel.view.surface) && (
        <div
          aria-label={SURFACES[panel.view.surface]}
          className="panel"
          inert={!isOnline || !isSameView(panel.view, { surface, row: selected })}
          role="group"
        >
          {panel.row && (
            <p>
              {panel.row.id}: {panel.row.text}
            </p>
          )}
          {panel.plugins.length === 0 && <p>ここに表示する Plugin はありません</p>}
          {panel.plugins.map((shown) => (
            <OnePlugin
              key={`${panel.view.surface}:${panel.row?.id}:${shown.plugin}`}
              plugin={store?.plugins.find(({ id }) => id === shown.plugin)}
              shown={shown}
              view={panel.view}
              workspace={workspace}
            />
          ))}
        </div>
      )}
    </>
  );
}

function OnePlugin({
  view,
  shown,
  plugin,
  workspace,
}: {
  view: SurfaceView;
  shown: PluginPanel;
  plugin: Plugin | undefined;
  workspace: Workspace;
}) {
  const { store, manager } = useHost();
  const isManager = useValue(store) !== null;
  const { plugin: id, tree: nodes, error, isBusy, isStopped } = shown;
  const [playError, setPlayError] = useState("");
  const tree = useMemo(() => nodes && buildTree(scoped(view, id, nodes)), [view, id, nodes]);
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
          act={(action) => workspace.act(view, id, action)}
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

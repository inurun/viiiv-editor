import { useSelected, useValue } from "@viiiv/client";
import { buildTree } from "@viiiv/ui-tree";
import { useMemo, useState } from "react";

import { ipc, type Plugin, type PluginPanel } from "./ipc";
import { play } from "./player";
import { Approval, usePlugins } from "./PluginSettings";
import { scoped, type Session } from "./session";
import { TreeView } from "./TreeView";

export function PanelView({ session }: { session: Session }) {
  const panel = useValue(session.panel);
  const selected = useSelected(session.selection);
  const plugins = usePlugins();
  if (!panel) return null;
  const { row } = panel;
  return (
    <div aria-label="選択中の行" className="panel" inert={row.id !== selected} role="group">
      <p>
        {row.id}: {row.text}
      </p>
      {panel.plugins.map((shown) => (
        <OnePlugin
          key={`${row.id}:${shown.plugin}`}
          plugin={plugins.find(({ id }) => id === shown.plugin)}
          row={row.id}
          session={session}
          shown={shown}
        />
      ))}
    </div>
  );
}

function OnePlugin({
  row,
  shown,
  plugin,
  session,
}: {
  row: number;
  shown: PluginPanel;
  plugin: Plugin | undefined;
  session: Session;
}) {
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
      {plugin && <Approval plugin={plugin} reload={session.reloadPanel} />}
      {tree && (
        <TreeView
          act={(action) => session.act(row, id, action)}
          play={(artifact) => {
            setPlayError("");
            play(id, artifact).catch((reason) => setPlayError(String(reason)));
          }}
          slots={session.slots}
          tree={tree}
        />
      )}
      {message && <p role="alert">{message}</p>}
      {isStopped && (
        <button onClick={() => void ipc.reloadPlugin(id).then(session.reloadPanel)} type="button">
          Plugin を読み込み直す
        </button>
      )}
    </section>
  );
}

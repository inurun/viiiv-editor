import { Accordion } from "@base-ui/react/accordion";
import { CaretDownIcon } from "@phosphor-icons/react/dist/csr/CaretDown";
import {
  isForOwners,
  isSameView,
  scoped,
  SURFACES,
  usePanel,
  useSelected,
  useValue,
  type PluginPanel,
  type Surface,
  type SurfaceView,
  type Workspace,
} from "@viiiv/client";
import { buildTree } from "@viiiv/ui-tree";
import { useMemo, useState } from "react";

import { useHost } from "../host";
import { play } from "../player";
import { Button } from "../ui/Button";
import { EmptyState, ErrorText } from "../ui/Notice";
import { AccessReview } from "./AccessReview";
import { TreeView } from "./TreeView";

// Whether a place for a surface is worth showing. A guest is not told, so every place is there.
export function useIsDeclared(surface: Surface) {
  const plugins = usePluginsAt(surface);
  return plugins ? plugins.length > 0 : !isForOwners(surface);
}

// The enabled plugins that have a place at a surface. Null if this person is not told.
export function usePluginsAt(surface: Surface) {
  const store = useValue(useHost().store);
  return (
    store?.plugins.filter(({ isEnabled, surfaces }) => isEnabled && surfaces.includes(surface)) ??
    null
  );
}

// `bare` leaves out the names, where only one plugin is shown.
type Shape = "sections" | "accordion" | "inline" | "bare";

// What the plugins show at a surface. Without `row` it follows the selection.
export function PluginPanels({
  workspace,
  surface,
  row,
  only,
  except,
  isOnline,
  shape = "sections",
}: {
  workspace: Workspace;
  surface: Surface;
  row?: number | null;
  only?: readonly string[];
  except?: readonly string[];
  isOnline: boolean;
  shape?: Shape;
}) {
  const panel = usePanel(workspace.panels, surface, row);
  const selected = useSelected(workspace.selection);
  const [closed, setClosed] = useState<readonly string[]>([]);
  const names = usePluginNames();
  if (!panel) return shape === "inline" ? null : <p className="note">読み込んでいます…</p>;

  const view = panel.view;
  const shown = panel.plugins.filter(
    ({ plugin }) => (only?.includes(plugin) ?? true) && !except?.includes(plugin),
  );
  const isStale = !isSameView(view, { surface, row: row === undefined ? selected : row });
  const bodies = shown.map((plugin) => ({
    plugin,
    body: (
      <PluginBody
        key={`${view.surface}:${view.row}:${plugin.plugin}`}
        shown={plugin}
        view={view}
        workspace={workspace}
      />
    ),
  }));

  return (
    <div
      aria-label={SURFACES[surface]}
      className={`panels ${shape}`}
      inert={!isOnline || isStale}
      role="group"
    >
      {shown.length === 0 && shape !== "inline" && (
        <EmptyState title="ここに表示する Plugin はありません" />
      )}
      {(shape === "inline" || shape === "bare") && bodies.map(({ body }) => body)}
      {shape === "sections" &&
        bodies.map(({ plugin, body }) => (
          <section aria-busy={plugin.isBusy} aria-label={plugin.plugin} key={plugin.plugin}>
            {bodies.length > 1 && <h3>{titleOf(plugin, names)}</h3>}
            {body}
          </section>
        ))}
      {shape === "accordion" && (
        <Accordion.Root
          multiple
          onValueChange={(open: string[]) =>
            setClosed([
              ...closed.filter((id) => !shown.some(({ plugin }) => plugin === id)),
              ...shown.flatMap(({ plugin }) => (open.includes(plugin) ? [] : [plugin])),
            ])
          }
          value={shown.flatMap(({ plugin }) => (closed.includes(plugin) ? [] : [plugin]))}
        >
          {bodies.map(({ plugin, body }) => (
            <Accordion.Item
              aria-busy={plugin.isBusy}
              className="fold"
              key={plugin.plugin}
              value={plugin.plugin}
            >
              <Accordion.Header>
                <Accordion.Trigger className="trigger">
                  {titleOf(plugin, names)}
                  <CaretDownIcon />
                </Accordion.Trigger>
              </Accordion.Header>
              <Accordion.Panel>{body}</Accordion.Panel>
            </Accordion.Item>
          ))}
        </Accordion.Root>
      )}
    </div>
  );
}

export function usePluginNames(): ReadonlyMap<string, string> {
  const store = useValue(useHost().store);
  return new Map(store?.plugins.map(({ id, name }) => [id, name]));
}

const titleOf = ({ plugin, isBusy }: PluginPanel, names: ReadonlyMap<string, string>) =>
  `${names.get(plugin) ?? plugin}${isBusy ? "（処理中）" : ""}`;

export function PluginBody({
  view,
  shown,
  workspace,
}: {
  view: SurfaceView;
  shown: PluginPanel;
  workspace: Workspace;
}) {
  const { store: source, manager } = useHost();
  const store = useValue(source);
  const { plugin: id, tree: nodes, error, isStopped } = shown;
  const plugin = store?.plugins.find((found) => found.id === id);
  const [playError, setPlayError] = useState("");
  const tree = useMemo(() => nodes && buildTree(scoped(view, id, nodes)), [view, id, nodes]);

  return (
    <div className="plugin">
      {plugin && <AccessReview plugin={plugin} />}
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
      <ErrorText error={error ?? playError} />
      {isStopped && store && (
        <Button onClick={() => void manager.reload(id).catch(() => {})}>
          Plugin を読み込み直す
        </Button>
      )}
    </div>
  );
}

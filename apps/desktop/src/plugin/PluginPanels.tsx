import { Accordion } from "@base-ui/react/accordion";
import { CaretDownIcon } from "@phosphor-icons/react/dist/csr/CaretDown";
import {
  isForOwners,
  isBlank,
  isSameView,
  scoped,
  usePanel,
  useSelected,
  useValue,
  type PluginPanel,
  type Surface,
  type SurfaceView,
  type Workspace,
} from "@viiiv/client";
import { useWords, type Words } from "@viiiv/i18n";
import { buildTree } from "@viiiv/ui-tree";
import { useMemo, useState, type ReactNode } from "react";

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
  const t = useWords();
  const panel = usePanel(workspace.panels, surface, row);
  const selected = useSelected(workspace.selection);
  const names = usePluginNames();
  if (!panel) return shape === "inline" ? null : <p className="note">{t.loading}</p>;

  const view = panel.view;
  const shown = panel.plugins.filter(
    (found) =>
      (only?.includes(found.plugin) ?? true) &&
      !except?.includes(found.plugin) &&
      !(surface === "inspector" && isBlank(found)),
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
      aria-label={t.surfaces[surface]}
      className={`panels ${shape}`}
      inert={!isOnline || isStale}
      role="group"
    >
      {shown.length === 0 && shape !== "inline" && <EmptyState title={t.plugin.nothingHere} />}
      {(shape === "inline" || shape === "bare") && bodies.map(({ body }) => body)}
      {shape === "sections" &&
        bodies.map(({ plugin, body }) => (
          <section aria-busy={plugin.isBusy} aria-label={plugin.plugin} key={plugin.plugin}>
            {bodies.length > 1 && <h3>{titleOf(t, plugin, names)}</h3>}
            {body}
          </section>
        ))}
      {shape === "accordion" && (
        <Folds
          folds={bodies.map(({ plugin, body }) => ({
            id: plugin.plugin,
            title: titleOf(t, plugin, names),
            isBusy: plugin.isBusy,
            body,
          }))}
        />
      )}
    </div>
  );
}

type Fold = { id: string; title: string; isBusy?: boolean; body: ReactNode };

export function Folds({ folds }: { folds: readonly Fold[] }) {
  const [closed, setClosed] = useState<readonly string[]>([]);
  const ids = folds.map(({ id }) => id);
  return (
    <Accordion.Root
      multiple
      onValueChange={(open: string[]) =>
        setClosed([
          ...closed.filter((id) => !ids.includes(id)),
          ...ids.filter((id) => !open.includes(id)),
        ])
      }
      value={ids.filter((id) => !closed.includes(id))}
    >
      {folds.map(({ id, title, isBusy, body }) => (
        <Accordion.Item aria-busy={isBusy} className="fold" key={id} value={id}>
          <Accordion.Header>
            <Accordion.Trigger className="trigger">
              {title}
              <CaretDownIcon />
            </Accordion.Trigger>
          </Accordion.Header>
          <Accordion.Panel>{body}</Accordion.Panel>
        </Accordion.Item>
      ))}
    </Accordion.Root>
  );
}

export function usePluginNames(): ReadonlyMap<string, string> {
  const t = useWords();
  const store = useValue(useHost().store);
  return new Map(store?.plugins.map(({ id, name }) => [id, t.say(name)]));
}

function titleOf(t: Words, { plugin, isBusy }: PluginPanel, names: ReadonlyMap<string, string>) {
  const name = names.get(plugin) ?? plugin;
  return isBusy ? t.plugin.working(name) : name;
}

export function PluginBody({
  view,
  shown,
  workspace,
}: {
  view: SurfaceView;
  shown: PluginPanel;
  workspace: Workspace;
}) {
  const t = useWords();
  const { store: source, manager } = useHost();
  const store = useValue(source);
  const { plugin: id, tree: nodes, error, isStopped } = shown;
  const plugin = store?.plugins.find((found) => found.id === id);
  const [playError, setPlayError] = useState<unknown>(null);
  const tree = useMemo(() => nodes && buildTree(scoped(view, id, nodes)), [view, id, nodes]);

  return (
    <div className="plugin">
      {plugin && <AccessReview plugin={plugin} />}
      {tree && (
        <TreeView
          act={(action) => workspace.act(view, id, action)}
          play={(artifact) => {
            setPlayError(null);
            play(() => workspace.artifact(id, artifact), artifact).catch(setPlayError);
          }}
          slots={workspace.slots}
          tree={tree}
        />
      )}
      <ErrorText error={error ?? playError} />
      {isStopped && store && (
        <Button onClick={() => void manager.reload(id).catch(() => {})}>{t.plugin.reload}</Button>
      )}
    </div>
  );
}

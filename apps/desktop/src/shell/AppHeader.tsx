import { ArrowUUpLeftIcon } from "@phosphor-icons/react/dist/csr/ArrowUUpLeft";
import { ArrowUUpRightIcon } from "@phosphor-icons/react/dist/csr/ArrowUUpRight";
import { CaretLeftIcon } from "@phosphor-icons/react/dist/csr/CaretLeft";
import { ExportIcon } from "@phosphor-icons/react/dist/csr/Export";
import { MagnifyingGlassIcon } from "@phosphor-icons/react/dist/csr/MagnifyingGlass";
import { PuzzlePieceIcon } from "@phosphor-icons/react/dist/csr/PuzzlePiece";
import { SidebarSimpleIcon } from "@phosphor-icons/react/dist/csr/SidebarSimple";
import { TextAlignLeftIcon } from "@phosphor-icons/react/dist/csr/TextAlignLeft";
import { createValue, usePeople, useValue, type ExportView, type Workspace } from "@viiiv/client";

import { useKeysOf } from "../commands/dispatcher";
import { useIsDeclared, usePluginsAt } from "../plugin/PluginPanels";
import type { Session } from "../session";
import { ShareButton } from "../screens/RemoteSettings";
import { PresenceTag } from "../script/RowList";
import { Button, IconButton } from "../ui/Button";
import { TextField } from "../ui/Field";
import { Choice } from "../ui/ToggleGroup";
import { isPlace, type Model, type Place, type Screen } from "./model";

type Props = {
  model: Model;
  screen: Screen;
  go: (screen: Screen) => void;
  // The screen that asked for this place, if one did.
  from: Screen | null;
  query: string;
  setQuery: (query: string) => void;
  hasSidebar: boolean;
  setHasSidebar: (isOpen: boolean) => void;
  hasInspector: boolean;
  setHasInspector: (isOpen: boolean) => void;
  openFind: () => void;
  openRelay: () => void;
};

const SEARCHES: Partial<Record<Place, string>> = {
  scripts: "Search scripts",
  assets: "Search assets",
  plugins: "Search Plugins",
  store: "Search Plugins",
};

const ORIGINS: Partial<Record<Screen, string>> = {
  export: "Export",
  scripts: "Scripts",
  assets: "Assets",
  plugins: "Plugins",
};

const NO_EXPORT = createValue<ExportView | null | undefined>(null);

const weightOf = (isOn: boolean) => (isOn ? "fill" : "regular");

export const AppHeader = (props: Props) =>
  isPlace(props.screen) ? (
    <PlaceHeader {...props} place={props.screen} />
  ) : (
    <ScriptHeader {...props} />
  );

function PlaceHeader({ place, from, go, query, setQuery }: Props & { place: Place }) {
  const search = SEARCHES[place];
  return (
    <header className="app-header">
      <div className="start">
        <Button look="quiet" onClick={() => go(from ?? "projects")}>
          <CaretLeftIcon />
          {from === null ? "Projects" : (ORIGINS[from] ?? "Script")}
        </Button>
      </div>
      {search && (
        <div className="search">
          <MagnifyingGlassIcon />
          <TextField
            isLabelHidden
            label={search}
            onValueChange={setQuery}
            placeholder={search}
            type="search"
            value={query}
          />
        </div>
      )}
    </header>
  );
}

function ScriptHeader(props: Props) {
  const { model, screen, go, hasSidebar, setHasSidebar, hasInspector, setHasInspector } = props;
  const { workspace, project, session, isOnline, elsewhere, shared } = model;
  const isWriting = screen === "script";
  const find = useKeysOf("editor.find");
  const sidebar = useKeysOf("core.toggleSidebar");
  const inspector = useKeysOf("core.toggleInspector");
  const canInspect = useIsDeclared("inspector");
  return (
    <header className="app-header">
      <div className="start">
        {!screen.startsWith("mode:") && (
          <IconButton
            aria-pressed={hasSidebar}
            keys={sidebar}
            label="Sidebar"
            onClick={() => setHasSidebar(!hasSidebar)}
          >
            <SidebarSimpleIcon weight={weightOf(hasSidebar)} />
          </IconButton>
        )}
        <Button className="project" look="quiet" onClick={() => go("scripts")}>
          <CaretLeftIcon />
          <span>{project?.name || "Project"}</span>
        </Button>
        {isWriting && workspace && (
          <>
            <History isOnline={isOnline} workspace={workspace} />
            {session && (
              <IconButton keys={find} label="Find and replace" onClick={props.openFind}>
                <MagnifyingGlassIcon />
              </IconButton>
            )}
            <Saving workspace={workspace} />
          </>
        )}
      </div>
      {workspace && (
        <Modes go={go} isElsewhere={elsewhere !== null} screen={screen} session={session} />
      )}
      <div className="end">
        {workspace && <People workspace={workspace} />}
        {elsewhere !== null && <span className="note">{elsewhere}</span>}
        {shared && (
          <ShareButton
            openRelay={props.openRelay}
            projects={shared}
            suggested={
              workspace
                ? { role: "guest", scope: { type: "scripts", ids: [workspace.at] } }
                : undefined
            }
          />
        )}
        {isWriting && workspace && canInspect && (
          <IconButton
            aria-pressed={hasInspector}
            keys={inspector}
            label="Inspector"
            onClick={() => setHasInspector(!hasInspector)}
          >
            <SidebarSimpleIcon mirrored weight={weightOf(hasInspector)} />
          </IconButton>
        )}
      </div>
    </header>
  );
}

function Modes({
  screen,
  go,
  isElsewhere,
  session,
}: Pick<Props, "screen" | "go"> & { isElsewhere: boolean; session: Session | null }) {
  const last = useValue(session?.exporting ?? NO_EXPORT);
  const plugins = usePluginsAt("mode-view");
  // A guest does not know which plugins are there.
  const unknown = isElsewhere ? [{ id: "", name: "Mode" }] : [];
  const modes = (plugins ?? unknown).map(({ id, name }) => ({
    value: `mode:${id}` as Screen,
    label: name,
    icon: PuzzlePieceIcon,
  }));
  return (
    <div className="modes">
      <Choice
        label="Mode"
        onChange={go}
        options={[
          { value: "script" as Screen, label: "Script", icon: TextAlignLeftIcon },
          {
            value: "export",
            label: last?.state === "running" ? `Export ${last.percent}%` : "Export",
            icon: ExportIcon,
          },
          ...modes,
        ]}
        value={screen}
      />
    </div>
  );
}

function History({ workspace, isOnline }: { workspace: Workspace; isOnline: boolean }) {
  const others = usePeople(workspace.people);
  const { canUndo, canRedo } = useValue(workspace.history);
  const [undo, redo] = [useKeysOf("core.undo"), useKeysOf("core.redo")];
  return (
    <>
      <IconButton
        disabled={!isOnline || !canUndo}
        keys={undo}
        label={others.length > 0 ? "Undo (your changes)" : "Undo"}
        onClick={workspace.undo}
      >
        <ArrowUUpLeftIcon />
      </IconButton>
      <IconButton
        disabled={!isOnline || !canRedo}
        keys={redo}
        label="Redo"
        onClick={workspace.redo}
      >
        <ArrowUUpRightIcon />
      </IconButton>
    </>
  );
}

// The style sheet shows it only after a while, so what the Host answers at once does not flicker.
function Saving({ workspace }: { workspace: Workspace }) {
  const isSaving = useValue(workspace.waiting) > 0;
  return (
    <span className="note" role="status">
      {isSaving && <span className="late">Saving…</span>}
    </span>
  );
}

function People({ workspace }: { workspace: Workspace }) {
  const others = usePeople(workspace.people);
  if (others.length === 0) return null;
  return (
    <span aria-label="People in this script" className="people" role="group">
      {others.map((person) => (
        <PresenceTag isShort key={person.id} person={person} />
      ))}
    </span>
  );
}

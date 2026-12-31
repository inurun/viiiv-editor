import { ArrowUUpLeftIcon } from "@phosphor-icons/react/dist/csr/ArrowUUpLeft";
import { ArrowUUpRightIcon } from "@phosphor-icons/react/dist/csr/ArrowUUpRight";
import { CaretLeftIcon } from "@phosphor-icons/react/dist/csr/CaretLeft";
import { ExportIcon } from "@phosphor-icons/react/dist/csr/Export";
import { MagnifyingGlassIcon } from "@phosphor-icons/react/dist/csr/MagnifyingGlass";
import { NotePencilIcon } from "@phosphor-icons/react/dist/csr/NotePencil";
import { PuzzlePieceIcon } from "@phosphor-icons/react/dist/csr/PuzzlePiece";
import { SidebarSimpleIcon } from "@phosphor-icons/react/dist/csr/SidebarSimple";
import { TextAlignLeftIcon } from "@phosphor-icons/react/dist/csr/TextAlignLeft";
import { usePeople, useValue, type Workspace } from "@viiiv/client";
import { useWords, type Words } from "@viiiv/i18n";

import { useKeysOf } from "../commands/dispatcher";
import { useIsDeclared, usePluginsAt } from "../plugin/PluginPanels";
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
  openText: () => void;
  openRelay: () => void;
};

const searchOf = ({ header, shop }: Words, place: Place) =>
  ({
    scripts: header.searchScripts,
    assets: header.searchAssets,
    plugins: shop.searchPlugins,
    store: shop.searchPlugins,
  })[place];

function originOf(t: Words, from: Screen | null) {
  const names: Partial<Record<Screen, string>> = {
    export: t.export,
    scripts: t.scriptList,
    assets: t.assets,
    plugins: t.plugins,
  };
  return from === null ? t.projects : (names[from] ?? t.script);
}

const weightOf = (isOn: boolean) => (isOn ? "fill" : "regular");

export const AppHeader = (props: Props) =>
  isPlace(props.screen) ? (
    <PlaceHeader {...props} place={props.screen} />
  ) : (
    <ScriptHeader {...props} />
  );

function PlaceHeader({ place, from, go, query, setQuery }: Props & { place: Place }) {
  const t = useWords();
  const search = searchOf(t, place);
  return (
    <header className="app-header">
      <div className="start">
        <Button look="quiet" onClick={() => go(from ?? "projects")}>
          <CaretLeftIcon />
          {originOf(t, from)}
        </Button>
      </div>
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
    </header>
  );
}

function ScriptHeader(props: Props) {
  const t = useWords();
  const { model, screen, go, hasSidebar, setHasSidebar, hasInspector, setHasInspector } = props;
  const { workspace, project, isOnline, elsewhere, shared } = model;
  const isWriting = screen === "script";
  const find = useKeysOf("editor.find");
  const asText = useKeysOf("editor.editAsText");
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
            label={t.header.sidebar}
            onClick={() => setHasSidebar(!hasSidebar)}
          >
            <SidebarSimpleIcon weight={weightOf(hasSidebar)} />
          </IconButton>
        )}
        <Button className="project" look="quiet" onClick={() => go("scripts")}>
          <CaretLeftIcon />
          <span>{(project && t.say(project.name)) || t.project}</span>
        </Button>
        {isWriting && workspace && (
          <>
            <History isOnline={isOnline} workspace={workspace} />
            <IconButton keys={find} label={t.find.title} onClick={props.openFind}>
              <MagnifyingGlassIcon />
            </IconButton>
            <IconButton
              disabled={!isOnline}
              keys={asText}
              label={t.asText.title}
              onClick={props.openText}
            >
              <NotePencilIcon />
            </IconButton>
            <Saving workspace={workspace} />
          </>
        )}
      </div>
      {workspace && (
        <Modes go={go} isElsewhere={elsewhere !== null} screen={screen} workspace={workspace} />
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
            label={t.header.inspector}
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
  workspace,
}: Pick<Props, "screen" | "go"> & { isElsewhere: boolean; workspace: Workspace }) {
  const t = useWords();
  const last = useValue(workspace.exporting);
  const plugins = usePluginsAt("mode-view");
  // A guest does not know which plugins are there.
  const unknown = isElsewhere ? [{ id: "", name: t.mode }] : [];
  const modes = (plugins ?? unknown).map(({ id, name }) => ({
    value: `mode:${id}` as Screen,
    label: t.say(name),
    icon: PuzzlePieceIcon,
  }));
  return (
    <div className="modes">
      <Choice
        label={t.mode}
        onChange={go}
        options={[
          { value: "script" as Screen, label: t.script, icon: TextAlignLeftIcon },
          {
            value: "export",
            label: last?.state === "running" ? t.header.exporting(last.percent) : t.export,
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
  const t = useWords();
  const others = usePeople(workspace.people);
  const { canUndo, canRedo } = useValue(workspace.history);
  const [undo, redo] = [useKeysOf("core.undo"), useKeysOf("core.redo")];
  return (
    <>
      <IconButton
        disabled={!isOnline || !canUndo}
        keys={undo}
        label={others.length > 0 ? t.header.undoOwn : t.header.undo}
        onClick={workspace.undo}
      >
        <ArrowUUpLeftIcon />
      </IconButton>
      <IconButton
        disabled={!isOnline || !canRedo}
        keys={redo}
        label={t.header.redo}
        onClick={workspace.redo}
      >
        <ArrowUUpRightIcon />
      </IconButton>
    </>
  );
}

// The style sheet shows it only after a while, so what the Host answers at once does not flicker.
function Saving({ workspace }: { workspace: Workspace }) {
  const t = useWords();
  const isSaving = useValue(workspace.waiting) > 0;
  return (
    <span className="note" role="status">
      {isSaving && <span className="late">{t.header.saving}</span>}
    </span>
  );
}

function People({ workspace }: { workspace: Workspace }) {
  const t = useWords();
  const others = usePeople(workspace.people);
  if (others.length === 0) return null;
  return (
    <span aria-label={t.header.people} className="people" role="group">
      {others.map((person) => (
        <PresenceTag isShort key={person.id} person={person} />
      ))}
    </span>
  );
}

import {
  useValue,
  watchExport,
  watchNotices,
  type ExportView,
  type ScriptKey,
  type SurfaceView,
} from "@viiiv/client";
import { currentWords, englishOf, useWords, type Text, type Words } from "@viiiv/i18n";
import { Fragment, useCallback, useEffect, useEffectEvent, useMemo, useState } from "react";

import { commandsOf, resolve, type Command } from "../commands/commands";
import { isTextField, useCommands, useShortcuts, type Run } from "../commands/dispatcher";
import { keybindings, useHost } from "../host";

import { PluginPanels } from "../plugin/PluginPanels";
import { AssetsScreen } from "../screens/AssetsScreen";
import { ExportScreen } from "../screens/ExportScreen";
import { PluginsScreen } from "../screens/PluginsScreen";
import { ScriptsScreen } from "../screens/ScriptsScreen";
import { SettingsScreen, type SettingsPage } from "../screens/SettingsScreen";
import { StoreScreen } from "../screens/StoreScreen";
import { ScriptScreen, type BottomTab } from "../script/ScriptScreen";
import { ScriptSettings } from "../script/ScriptSettings";
import { Button } from "../ui/Button";
import { EmptyState } from "../ui/Notice";
import { tell, tellToStay } from "../ui/Toaster";
import { AppHeader } from "./AppHeader";
import { isPlace, StayContext, type Model, type Screen } from "./model";
import { NewScript, type Start } from "./NewScript";
import { Sidebar } from "./Sidebar";

const nameOf = ({ projectId, scriptId }: ScriptKey) => `${projectId}/${scriptId}`;
const NARROW = 900;

// Everything in the window. Each region below renders only for its own state.
export function Shell({ model }: { model: Model }) {
  const t = useWords();
  const { workspace, isOnline, banner, project } = model;
  const [screen, setScreen] = useState<Screen>("script");
  // Where the settings and the store go back to.
  const [from, setFrom] = useState<Screen | null>(null);
  const [settingsPage, setSettingsPage] = useState<SettingsPage>("account");
  const [query, setQuery] = useState("");
  const [isWide] = useState(() => window.innerWidth >= NARROW);
  const [hasSidebar, setHasSidebar] = useState(isWide);
  const [hasInspector, setHasInspector] = useState(isWide);
  const [bottom, setBottom] = useState<BottomTab | null>(isWide ? "timeline" : null);
  const [isFinding, setIsFinding] = useState(false);
  const [isEditingText, setIsEditingText] = useState(false);
  const shown = workspace && nameOf(workspace.at);
  const [before, setBefore] = useState(shown);
  // The text that was open is not that of the next Script.
  if (shown !== before) {
    setBefore(shown);
    setIsEditingText(false);
  }
  const [isSettingUp, setIsSettingUp] = useState(false);
  const [creating, setCreating] = useState<Start | null>(null);

  function go(next: Screen, back: Screen | null = null) {
    setScreen(next);
    setFrom(back);
    setQuery("");
  }

  function open(script: string) {
    model.open(script);
    go("script");
  }

  function openSettings(page: SettingsPage) {
    setSettingsPage(page);
    go("settings", screen);
  }

  // The same in every render, since it reaches the rows.
  const setUp = useCallback(() => setIsSettingUp(true), []);

  function getPlugins() {
    setIsSettingUp(false);
    go("store", screen);
  }

  const { store, shortcuts } = useHost();
  const [installed, allowed, chosen] = [
    useValue(store),
    useValue(shortcuts),
    useValue(keybindings),
  ];
  const resolved = useMemo(
    () => resolve(commandsOf(installed, allowed), chosen ?? {}),
    [installed, allowed, chosen],
  );
  useShortcuts(resolved);

  // The focus stays in the field, so nothing else sends what is being typed there.
  async function act(title: string, view: SurfaceView, plugin: string, action: string) {
    if (!workspace) return;
    if (!(await workspace.slots.commitAll())) {
      tell(title, t.shell.notStarted);
      return;
    }
    workspace.act(view, plugin, action);
    if (view.surface === "review-panel") {
      if (bottom !== "issues") setBottom("suggestions");
      if (screen !== "script") tell(title, t.shell.startedReview);
    }
    if (view.surface === "export-target" && screen !== "export") {
      tell(title, t.shell.startedExport);
    }
  }

  // The Host does it as for a press of a button, so it checks the same.
  function runPlugin({ title: named, when, target }: Command) {
    if (!workspace || !isOnline || !target || isPlace(screen) || screen === "projects")
      return false;
    const { plugin, surface, action } = target;
    const title = t.say(named);
    if (when === "script") {
      void act(title, { surface, row: null }, plugin, action);
      return;
    }
    const row = workspace.selection.get();
    if (screen !== "script" || row === null) return false;
    if (when === "line" && workspace.rows.get(row)?.kind !== "line") return false;
    void act(title, { surface, row }, plugin, action);
  }

  const inScript = workspace !== null && !isPlace(screen);
  const isWriting = workspace !== null && screen === "script";
  const runs: Record<string, Run> = {
    "core.undo"({ target }) {
      if (!isWriting || !isOnline || isTyping(target)) return false;
      workspace.undo();
    },
    "core.redo"({ target }) {
      if (!isWriting || !isOnline || isTyping(target)) return false;
      workspace.redo();
    },
    "core.openScript": () => inScript && go("script"),
    "core.openExport": () => inScript && go("export"),
    "core.openScriptSettings": () => inScript && setIsSettingUp(true),
    "core.openSettings": () => openSettings("account"),
    "core.toggleSidebar": () => inScript && setHasSidebar(!hasSidebar),
    "core.toggleInspector": () => isWriting && setHasInspector(!hasInspector),
    "core.toggleBottomPanel": () => isWriting && setBottom(bottom ? null : "timeline"),
    "editor.find": () => isWriting && setIsFinding(true),
    "editor.editAsText": () => isWriting && isOnline && setIsEditingText(true),
  };
  useCommands((command) => {
    if (screen === "settings") return undefined;
    return command.target ? () => runPlugin(command) : runs[command.id];
  });

  // An error of the Host has no place of its own.
  useEffect(() => {
    if (!workspace) return undefined;
    return workspace.error.subscribe(() => {
      const error = workspace.error.get();
      if (error === "") return;
      const words = currentWords();
      tell(words.somethingWrong, describeError(words, error));
    });
  }, [workspace]);

  const tellExport = useEffectEvent((last: ExportView) => {
    if (screen === "export") return;
    if (last.state === "done") tell(t.shell.exportFinished, last.file);
    else tell(t.shell.exportStopped, t.shell.exportStoppedNote(last.file));
  });
  useEffect(() => {
    if (!workspace) return undefined;
    return watchExport(workspace.exporting, (last) => tellExport(last));
  }, [workspace]);

  useEffect(() => {
    if (!workspace) return undefined;
    return watchNotices(workspace, (text) => {
      const words = currentWords();
      tellToStay(words.shell.changedOutside, words.say(text));
    });
  }, [workspace]);

  if (screen === "projects") {
    return (
      <div className="shell">
        <header className="app-header">
          <strong>viiiv</strong>
          <Button className="end" look="quiet" onClick={() => openSettings("account")}>
            {t.settings}
          </Button>
        </header>
        {banner}
        <main className="page narrow">
          <StayContext value={() => go("scripts")}>{model.projects}</StayContext>
        </main>
      </div>
    );
  }
  if (screen === "settings") {
    return (
      <div className="shell">
        {banner}
        <SettingsScreen
          back={() => go(from ?? "script")}
          initial={settingsPage}
          isElsewhere={model.elsewhere !== null}
          isOnline={isOnline}
          project={project}
          shared={model.shared}
          workspace={workspace}
        />
      </div>
    );
  }

  return (
    <div className="shell">
      <AppHeader
        from={from}
        go={go}
        hasInspector={hasInspector}
        hasSidebar={hasSidebar}
        model={model}
        openFind={() => setIsFinding(true)}
        openText={() => setIsEditingText(true)}
        openRelay={() => openSettings("relay")}
        query={query}
        screen={screen}
        setHasInspector={setHasInspector}
        setHasSidebar={setHasSidebar}
        setQuery={setQuery}
      />
      {banner}
      <div className="desk">
        {(isPlace(screen) || (hasSidebar && !screen.startsWith("mode:"))) && (
          <Sidebar
            create={model.create && setCreating}
            go={go}
            model={model}
            open={open}
            openScriptSettings={setUp}
            openSettings={() => openSettings("account")}
            screen={screen}
          />
        )}
        <main>
          {isPlace(screen) ? (
            <div className="page">
              {screen === "scripts" && (
                <ScriptsScreen
                  create={model.create && setCreating}
                  describe={model.describeScripts}
                  manage={model.manageScripts}
                  open={open}
                  project={project?.id ?? ""}
                  query={query}
                  scripts={project?.scripts ?? []}
                  workspace={workspace}
                />
              )}
              {screen === "assets" && (
                <AssetsScreen
                  assets={model.assets}
                  key={project?.id}
                  project={project?.id ?? ""}
                  query={query}
                />
              )}
              {screen === "plugins" && (
                <PluginsScreen isOnline={isOnline} query={query} workspace={workspace} />
              )}
              {screen === "store" && <StoreScreen query={query} />}
            </div>
          ) : workspace ? (
            // Nothing that belongs to one Script may stay for the next one.
            <Fragment key={nameOf(workspace.at)}>
              {screen === "script" && (
                <ScriptScreen
                  bottom={bottom}
                  hasInspector={hasInspector}
                  isEditingText={isEditingText}
                  isFinding={isFinding}
                  isOnline={isOnline}
                  getPlugins={getPlugins}
                  setBottom={setBottom}
                  setIsEditingText={setIsEditingText}
                  setIsFinding={setIsFinding}
                  workspace={workspace}
                />
              )}
              {screen === "export" && (
                <ExportScreen
                  getPlugins={getPlugins}
                  isHere={model.elsewhere === null}
                  isOnline={isOnline}
                  workspace={workspace}
                />
              )}
              {screen.startsWith("mode:") && (
                <div className="page">
                  <PluginPanels
                    isOnline={isOnline}
                    only={screen === "mode:" ? undefined : [screen.slice("mode:".length)]}
                    row={null}
                    surface="mode-view"
                    workspace={workspace}
                  />
                </div>
              )}
              <ScriptSettings
                flush={model.flush}
                getPlugins={getPlugins}
                isOnline={isOnline}
                isOpen={isSettingUp}
                setIsOpen={setIsSettingUp}
                workspace={workspace}
              />
            </Fragment>
          ) : (
            <EmptyState
              title={project?.scripts.length === 0 ? t.shell.noScripts : t.shell.chooseScript}
            />
          )}
        </main>
      </div>
      {model.create && (
        <NewScript
          close={() => setCreating(null)}
          create={model.create}
          getPlugins={getPlugins}
          isOnline={isOnline}
          start={creating}
          workspace={workspace}
          write={() => go("script")}
        />
      )}
    </div>
  );
}

// The text field undoes what the Host does not know yet.
function isTyping(target: EventTarget | null) {
  if (!isTextField(target)) return false;
  return target.closest("[data-row]") === null || target.dataset.editing !== undefined;
}

const describeError = (t: Words, error: Text) =>
  englishOf(error).includes("capability not approved") ? t.plugin.needsAccess : t.say(error);

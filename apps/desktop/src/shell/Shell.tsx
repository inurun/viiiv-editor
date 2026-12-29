import type { ScriptKey } from "@viiiv/client";
import { Fragment, useCallback, useEffect, useEffectEvent, useState } from "react";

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
import { tell } from "../ui/Toaster";
import { AppHeader } from "./AppHeader";
import { isPlace, StayContext, type Model, type Screen } from "./model";
import { NewScript, type Start } from "./NewScript";
import { Sidebar } from "./Sidebar";

const nameOf = ({ projectId, scriptId }: ScriptKey) => `${projectId}/${scriptId}`;
const NARROW = 900;

// Everything in the window. Each region below renders only for its own state.
export function Shell({ model }: { model: Model }) {
  const { workspace, session, isOnline, banner, project } = model;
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

  const press = useEffectEvent((event: KeyboardEvent) => {
    if (!(event.metaKey || event.ctrlKey) || event.altKey || !workspace) return;
    const key = event.key.toLowerCase();
    if (key === "f" && session && screen === "script") {
      event.preventDefault();
      setIsFinding(true);
    }
    if (key !== "z" || !isOnline || screen !== "script" || isTyping(event.target)) return;
    event.preventDefault();
    if (event.shiftKey) workspace.redo();
    else workspace.undo();
  });
  useEffect(() => {
    const listener = (event: KeyboardEvent) => press(event);
    document.addEventListener("keydown", listener);
    return () => document.removeEventListener("keydown", listener);
  }, []);

  // An error of the Host has no place of its own.
  useEffect(() => {
    if (!workspace) return undefined;
    return workspace.error.subscribe(() => {
      const error = workspace.error.get();
      if (error !== "") tell("Something went wrong", describeError(error));
    });
  }, [workspace]);

  if (screen === "projects") {
    return (
      <div className="shell">
        <header className="app-header">
          <strong>viiiv</strong>
          <Button className="end" look="quiet" onClick={() => openSettings("account")}>
            Settings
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
                  isFinding={isFinding}
                  isOnline={isOnline}
                  getPlugins={getPlugins}
                  session={session}
                  setBottom={setBottom}
                  setIsFinding={setIsFinding}
                  workspace={workspace}
                />
              )}
              {screen === "export" && (
                <ExportScreen getPlugins={getPlugins} isOnline={isOnline} workspace={workspace} />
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
                getPlugins={getPlugins}
                isOnline={isOnline}
                isOpen={isSettingUp}
                session={session}
                setIsOpen={setIsSettingUp}
                workspace={workspace}
              />
            </Fragment>
          ) : (
            <EmptyState
              title={project?.scripts.length === 0 ? "No scripts yet" : "Choose a script"}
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
  if (!(target instanceof HTMLElement) || !target.matches("input, textarea")) return false;
  return target.closest("[data-row]") === null || target.dataset.editing !== undefined;
}

const describeError = (error: string) =>
  error.includes("capability not approved")
    ? "The Plugin has no access for this yet. An owner of the PC can allow it in Plugins."
    : error;

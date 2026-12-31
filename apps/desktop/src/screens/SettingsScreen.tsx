import { CaretLeftIcon } from "@phosphor-icons/react/dist/csr/CaretLeft";
import { describeApp, useValue, type Store, type Workspace } from "@viiiv/client";
import { useWords } from "@viiiv/i18n";
import { useState } from "react";

import { useAction } from "../action";
import { useHost } from "../host";
import type { Project } from "../ipc";
import { PluginPanels, usePluginsAt } from "../plugin/PluginPanels";
import type { Model } from "../shell/model";
import { Button } from "../ui/Button";
import { Confirm } from "../ui/Dialog";
import { TextField } from "../ui/Field";
import { ErrorText } from "../ui/Notice";
import { Tabs, type Tab } from "../ui/Tabs";
import { AccountSettings } from "./AccountSettings";
import { useRefresh } from "./CatalogStatus";
import { KeybindingSettings } from "./KeybindingSettings";
import { LanguageSettings } from "./LanguageSettings";
import { DeviceSettings, RelaySettings } from "./RemoteSettings";

export type SettingsPage = "account" | "devices" | "relay" | "language" | "keybindings" | "updates";

export function SettingsScreen({
  project,
  workspace,
  shared,
  isElsewhere,
  isOnline,
  initial,
  back,
}: {
  project: Model["project"];
  // What a plugin shows about itself still needs a Script to act in.
  workspace: Workspace | null;
  shared: readonly Project[] | null;
  isElsewhere: boolean;
  isOnline: boolean;
  initial?: SettingsPage;
  back: () => void;
}) {
  const t = useWords();
  const host = useHost();
  const store = useValue(host.store);
  const account = useValue(host.account);
  const plugins = usePluginsAt("plugin-page") ?? [];
  const [page, setPage] = useState<string>(initial ?? "account");
  const [query, setQuery] = useState("");
  // The language and the keys belong to this PC, so they are all that a guest finds here.
  const isGuest = isElsewhere && !store && !account;
  const top = (
    <>
      <Button look="quiet" onClick={back}>
        <CaretLeftIcon />
        {t.back}
      </Button>
      <TextField
        isLabelHidden
        label={t.settingsPage.search}
        onValueChange={setQuery}
        placeholder={t.search}
        type="search"
        value={query}
      />
      {isGuest && <p className="note">{t.settingsPage.onlyOwners}</p>}
    </>
  );
  const ofProject = t.settingsPage.ofProject(t.say(project?.name ?? ""));
  const { app } = t.settingsPage;
  const language: Tab = {
    id: "language",
    label: t.language.title,
    group: app,
    content: <LanguageSettings />,
  };
  const keybindings: Tab = {
    id: "keybindings",
    label: t.keys.title,
    group: app,
    content: <KeybindingSettings isReadOnly={isElsewhere} />,
  };
  const ofOwners: Tab[] = [
    ...(project
      ? [
          {
            id: "general",
            label: t.settingsPage.general,
            group: ofProject,
            content: <General project={project} />,
          },
          ...plugins.map(({ id, name }) => ({
            id: `plugin:${id}`,
            label: t.say(name),
            group: ofProject,
            content: (
              <section aria-label={t.say(name)}>
                <h2>{t.say(name)}</h2>
                {workspace ? (
                  <PluginPanels
                    isOnline={isOnline}
                    only={[id]}
                    row={null}
                    shape="bare"
                    surface="plugin-page"
                    workspace={workspace}
                  />
                ) : (
                  <p className="note">{t.plugin.openScriptForSettings}</p>
                )}
              </section>
            ),
          })),
        ]
      : []),
    {
      id: "account",
      label: t.account.title,
      group: app,
      content: <AccountSettings isElsewhere={isElsewhere} />,
    },
    ...(shared
      ? [
          {
            id: "devices",
            label: t.share.devices,
            group: app,
            content: <DeviceSettings openRelay={() => setPage("relay")} projects={shared} />,
          },
          { id: "relay", label: t.relay.title, group: app, content: <RelaySettings /> },
        ]
      : []),
    language,
    keybindings,
    {
      id: "updates",
      label: t.app.updates,
      group: app,
      content: store && <AppSection store={store} />,
    },
  ];
  const pages = isGuest ? [language, keybindings] : ofOwners;
  const shown = pages.some(({ id }) => id === page) ? page : pages[0]!.id;
  const wanted = query.trim().toLowerCase();
  // The open page stays, whatever a person looks for.
  const found = pages.filter(
    ({ id, label, group }) => id === shown || `${group} ${label}`.toLowerCase().includes(wanted),
  );
  return (
    <div className="settings">
      <Tabs
        isVertical
        label={t.settings}
        onChange={setPage}
        tabs={found.map((tab) => ({
          ...tab,
          content: (
            <>
              <p className="note crumbs">
                {tab.group} › {tab.label}
              </p>
              {tab.content}
            </>
          ),
        }))}
        top={top}
        value={shown}
      />
    </div>
  );
}

const General = ({
  project: { name, path, scripts },
}: {
  project: NonNullable<Model["project"]>;
}) => {
  const t = useWords();
  return (
    <section aria-label={t.settingsPage.general}>
      <h2>{t.settingsPage.general}</h2>
      <ul className="box">
        <li>
          <span className="grow">{t.name}</span>
          <span className="note">{t.say(name)}</span>
        </li>
        {path && (
          <li>
            <span className="grow">{t.settingsPage.folder}</span>
            <span className="note">{path}</span>
          </li>
        )}
        <li>
          <span className="grow">{t.scriptList}</span>
          <span className="note">{t.scripts(scripts.length)}</span>
        </li>
      </ul>
    </section>
  );
};

function AppSection({ store }: { store: Store }) {
  const t = useWords();
  const { manager } = useHost();
  const { app } = store;
  const refresh = useRefresh(store);
  const update = useAction();
  const isBusy = refresh.isPending || app.state === "checking" || app.state === "installing";
  return (
    <section aria-label={t.app.title}>
      <h2>viiiv {app.version}</h2>
      <p role="status">{describeApp(t, app)}</p>
      {app.state === "available" && app.release.notes !== "" && <pre>{app.release.notes}</pre>}
      <div className="inline">
        {app.state !== "unconfigured" && (
          <Button disabled={isBusy} onClick={refresh.run}>
            {t.app.check}
          </Button>
        )}
        {app.state === "available" && (
          <Confirm
            isBusy={isBusy || update.isPending}
            label={t.updateTo(app.release.version)}
            note={t.app.updateNote}
            run={() => update.mutate(() => manager.updateApp(app.release.version))}
          />
        )}
      </div>
      <ErrorText error={refresh.error ?? update.error} />
    </section>
  );
}

import { CaretLeftIcon } from "@phosphor-icons/react/dist/csr/CaretLeft";
import {
  APP_UPDATE_NOTE,
  describeApp,
  plural,
  useValue,
  type AppStatus,
  type Workspace,
} from "@viiiv/client";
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
import { KeybindingSettings } from "./KeybindingSettings";
import { DeviceSettings, RelaySettings } from "./RemoteSettings";

export type SettingsPage = "account" | "devices" | "relay" | "keybindings" | "updates";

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
  const host = useHost();
  const store = useValue(host.store);
  const account = useValue(host.account);
  const plugins = usePluginsAt("plugin-page") ?? [];
  const [page, setPage] = useState<string>(initial ?? "account");
  const [query, setQuery] = useState("");
  // The keys belong to this PC, so they are all that a guest finds here.
  const isGuest = isElsewhere && !store && !account;
  const top = (
    <>
      <Button look="quiet" onClick={back}>
        <CaretLeftIcon />
        Back
      </Button>
      <TextField
        isLabelHidden
        label="Search settings"
        onValueChange={setQuery}
        placeholder="Search"
        type="search"
        value={query}
      />
      {isGuest && <p className="note">Only an owner of the PC can change its settings</p>}
    </>
  );
  const ofProject = `Project ${project?.name ?? ""}`;
  const keybindings: Tab = {
    id: "keybindings",
    label: "Keybindings",
    group: "App",
    content: <KeybindingSettings isReadOnly={isElsewhere} />,
  };
  const ofOwners: Tab[] = [
    ...(project
      ? [
          {
            id: "general",
            label: "General",
            group: ofProject,
            content: <General project={project} />,
          },
          ...plugins.map(({ id, name }) => ({
            id: `plugin:${id}`,
            label: name,
            group: ofProject,
            content: (
              <section aria-label={name}>
                <h2>{name}</h2>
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
                  <p className="note">Open a script to see its settings</p>
                )}
              </section>
            ),
          })),
        ]
      : []),
    {
      id: "account",
      label: "Account",
      group: "App",
      content: <AccountSettings isElsewhere={isElsewhere} />,
    },
    ...(shared
      ? [
          {
            id: "devices",
            label: "Devices",
            group: "App",
            content: <DeviceSettings openRelay={() => setPage("relay")} projects={shared} />,
          },
          { id: "relay", label: "Relay", group: "App", content: <RelaySettings /> },
        ]
      : []),
    keybindings,
    {
      id: "updates",
      label: "Updates",
      group: "App",
      content: store && <AppSection app={store.app} />,
    },
  ];
  const pages = isGuest ? [keybindings] : ofOwners;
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
        label="Settings"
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
}) => (
  <section aria-label="General">
    <h2>General</h2>
    <ul className="box">
      <li>
        <span className="grow">Name</span>
        <span className="note">{name}</span>
      </li>
      {path && (
        <li>
          <span className="grow">Folder</span>
          <span className="note">{path}</span>
        </li>
      )}
      <li>
        <span className="grow">Scripts</span>
        <span className="note">{plural(scripts.length, "script")}</span>
      </li>
    </ul>
  </section>
);

export function AppSection({ app }: { app: AppStatus }) {
  const { manager } = useHost();
  const action = useAction();
  return (
    <section aria-label="viiiv app">
      <h2>viiiv {app.version}</h2>
      <p>{describeApp(app)}</p>
      {app.state === "available" && app.release.notes !== "" && <pre>{app.release.notes}</pre>}
      <div className="inline">
        <Button disabled={action.isPending} onClick={() => action.mutate(manager.refresh)}>
          Check for updates
        </Button>
        {app.state === "available" && (
          <Confirm
            isBusy={action.isPending}
            label={`Update to ${app.release.version}`}
            note={APP_UPDATE_NOTE}
            run={() => action.mutate(() => manager.updateApp(app.release.version))}
          />
        )}
      </div>
      <ErrorText error={action.error} />
    </section>
  );
}

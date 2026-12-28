import { ROLES, useValue } from "@viiiv/client";
import { connectHost, type RemoteHost } from "@viiiv/remote";
import { useState } from "react";

import { AccountSettings } from "./AccountSettings";
import { Desk } from "./Desk";
import { HostContext } from "./host";
import { ipc, type JoinedHost } from "./ipc";
import { NewName, ScriptPicker } from "./pickers";
import { StoreView } from "./StoreView";
import { tracer } from "./trace";

const STATES = {
  connecting: "接続しています…",
  online: "接続中",
  refused: "相手の PC に拒否されました。新しい招待コードで参加し直してください。",
};

function connect(host: JoinedHost) {
  let known = host;
  // The person can go on without it, since the Host still knows this PC.
  const save = (change: Partial<JoinedHost>) => {
    known = { ...known, ...change };
    ipc.updateJoined(known).catch(() => {});
  };
  return connectHost({
    pairing: host.pairing,
    name: host.me,
    last: host.last,
    random: (length) => crypto.getRandomValues(new Uint8Array(length)),
    onPaired: (pairing) => save({ pairing }),
    onOpened: (last) => save({ last }),
    ...(tracer && {
      wrapSlots: tracer.slots,
      measure: (action, run) => tracer!.measure(`host.${action}`, run),
    }),
  });
}

let connection: RemoteHost | null = null;

// This PC is one device to the Host, so its window has one connection for as long as it lives.
function connectionTo(joined: JoinedHost) {
  if (connection) return connection;
  const connected = connect(joined);
  document.addEventListener("visibilitychange", () => {
    if (document.visibilityState === "visible") connected.wake();
  });
  globalThis.addEventListener("online", connected.wake);
  connection = connected;
  return connected;
}

// The window of a Host on another PC.
export function JoinedView({ host: joined }: { host: JoinedHost }) {
  const [host] = useState(() => connectionTo(joined));
  return <Connected host={host} name={joined.name} />;
}

function Connected({ host, name }: { host: RemoteHost; name: string }) {
  const state = useValue(host.state);
  const access = useValue(host.access);
  const workspace = useValue(host.workspace);
  const notice = useValue(host.notice);
  const [chosen, setChosen] = useState<string | null>(null);
  const projects = access?.projects ?? [];
  const projectId = chosen ?? workspace?.at.projectId;
  const project = projects.find(({ id }) => id === projectId) ?? projects[0];
  const isOnline = state === "online";

  return (
    <HostContext value={host}>
      <header>
        <strong>{name}</strong>
        <span role="status">
          {STATES[state]}
          {isOnline && access && `（${ROLES[access.role]}）`}
        </span>
        <label>
          Project
          <select onChange={({ target }) => setChosen(target.value)} value={project?.id ?? ""}>
            {projects.map(({ id, name: label }) => (
              <option key={id} value={id}>
                {label}
              </option>
            ))}
          </select>
        </label>
        {project && (
          <ScriptPicker
            open={(scriptId) => {
              setChosen(null);
              host.open({ projectId: project.id, scriptId });
            }}
            opened={workspace?.at.projectId === project.id ? workspace.at.scriptId : null}
            scripts={project.scripts}
          />
        )}
        {project?.canCreateScripts && (
          <NewName
            create={async (script) => {
              await host.createScript(project.id, script);
              setChosen(null);
            }}
            label="新しい Script"
          />
        )}
        {access?.canCreateProjects && (
          <NewName
            create={async (label) => {
              await host.createProject(label);
              setChosen(null);
            }}
            label="新しい Project"
          />
        )}
      </header>
      {notice && <p role="alert">{notice}</p>}
      <Desk isOnline={isOnline} session={null} workspace={workspace}>
        <AccountSettings />
        <StoreView />
      </Desk>
    </HostContext>
  );
}

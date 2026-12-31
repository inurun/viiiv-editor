import { PlusIcon } from "@phosphor-icons/react/dist/csr/Plus";
import { useValue } from "@viiiv/client";
import { useWords } from "@viiiv/i18n";
import { connectHost, type RemoteHost } from "@viiiv/remote";
import { use, useState } from "react";

import { HostContext } from "../host";
import { ipc, type JoinedHost } from "../ipc";
import { speaker } from "../player";
import { tracer } from "../trace";
import { Button, IconButton } from "../ui/Button";
import { Dialog } from "../ui/Dialog";
import { Banner } from "../ui/Notice";
import { StayContext } from "./model";
import { NameDialog } from "./NameDialog";
import { Shell } from "./Shell";

// The person can go on without it, since the Host still knows this PC.
const ignore = () => {};

function connect(host: JoinedHost) {
  const { secret } = host.pairing;
  return connectHost({
    pairing: host.pairing,
    name: host.me,
    last: host.last,
    hasKeys: true,
    speaker,
    random: (length) => crypto.getRandomValues(new Uint8Array(length)),
    onPaired: () => void (secret && ipc.joinedPaired(secret).catch(ignore)),
    onOpened: (last) => void ipc.joinedOpened(last).catch(ignore),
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
  const t = useWords();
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
      <Shell
        model={{
          project,
          workspace: workspace && workspace.at.projectId === project?.id ? workspace : null,
          isOnline,
          elsewhere: access ? `${name} · ${t.roles[access.role]}` : name,
          shared: null,
          open(scriptId) {
            if (!project) return;
            setChosen(null);
            host.open({ projectId: project.id, scriptId });
          },
          ...(project?.canCreateScripts && {
            async create(script: string) {
              await host.createScript(project.id, script);
              setChosen(null);
            },
          }),
          describeScripts: async (query) =>
            project ? host.describeScripts(project.id, query) : [],
          ...(project?.canOrganize && {
            manageScripts: {
              rename: (scriptId, to) => host.renameScript({ projectId: project.id, scriptId }, to),
              async remove(scriptId) {
                await host.deleteScript({ projectId: project.id, scriptId });
              },
            },
            assets: {
              assets: () => host.assets(project.id),
              asset: (path, signal) => host.asset(project.id, path, signal),
            },
          }),
          banner: (state !== "online" || notice) && (
            <Banner>
              {state !== "online" && t.join[state]}
              {notice && <span role="alert">{t.say(notice)}</span>}
              {state === "refused" && <JoinAgain name={name} />}
            </Banner>
          ),
          projects: <JoinedProjects host={host} name={name} show={setChosen} />,
        }}
      />
    </HostContext>
  );
}

// This window may not add a PC, so it only tells how.
const JoinAgain = ({ name }: { name: string }) => {
  const t = useWords();
  return (
    <Dialog title={t.join.again} trigger={<Button>{t.join.again}</Button>}>
      <p>{t.join.askOwner(name)}</p>
      <p>{t.join.howTo}</p>
    </Dialog>
  );
};

function JoinedProjects({
  host,
  name,
  show,
}: {
  host: RemoteHost;
  name: string;
  // Null for the one that the Host opens.
  show: (project: string | null) => void;
}) {
  const t = useWords();
  const access = useValue(host.access);
  const stay = use(StayContext);
  return (
    <>
      <div className="title">
        <h1>{name}</h1>
        {access?.canCreateProjects && (
          <NameDialog
            create={async (label) => {
              await host.createProject(label);
              show(null);
              stay();
            }}
            label={t.projectList.projectName}
            title={t.projectList.create}
            trigger={
              <IconButton label={t.projectList.create}>
                <PlusIcon />
              </IconButton>
            }
          />
        )}
      </div>
      <ul aria-label={t.projects} className="box">
        {access?.projects.map(({ id, name: label }) => (
          <li key={id}>
            <Button
              className="grow"
              look="quiet"
              onClick={() => {
                show(id);
                stay();
              }}
            >
              <strong>{t.say(label)}</strong>
            </Button>
          </li>
        ))}
      </ul>
    </>
  );
}

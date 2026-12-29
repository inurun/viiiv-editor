import { PlusIcon } from "@phosphor-icons/react/dist/csr/Plus";
import { useValue } from "@viiiv/client";
import { use, useState } from "react";

import { useAction } from "../action";
import { formatDay } from "../day";
import { projects as source } from "../host";
import { ipc, type Project } from "../ipc";
import { StayContext } from "../shell/model";
import { NameForm } from "../shell/NameForm";
import { Button, IconButton } from "../ui/Button";
import { Confirm, Dialog } from "../ui/Dialog";
import { Menu } from "../ui/Menu";
import { ErrorText } from "../ui/Notice";
import { JoinedHosts, JoinForm } from "./JoinSettings";

const DIALOGS = {
  create: "New Project",
  register: "Open folder",
  join: "Join another PC",
};
type DialogName = keyof typeof DIALOGS;

// What the Host says of a folder that has no Scripts.
const NOT_A_PROJECT = "this folder is not a Project yet";

const register = async (path: string, canMake: boolean) =>
  ipc.openProject(await ipc.registerProject(path, canMake));

export function ProjectsScreen({ shown }: { shown: string }) {
  const projects = useValue(source) ?? [];
  const stay = use(StayContext);
  const change = useAction();
  const [dialog, setDialog] = useState<DialogName | null>(null);
  const [locating, setLocating] = useState<Project | null>(null);
  // A folder that becomes a Project only if the person says so.
  const [plain, setPlain] = useState<string | null>(null);
  const close = () => setDialog(null);
  return (
    <>
      <div className="title">
        <h1>Projects</h1>
        <Menu
          items={Object.entries(DIALOGS).map(([name, label]) => ({
            label,
            run: () => setDialog(name as DialogName),
          }))}
          trigger={
            <IconButton label="Add Project">
              <PlusIcon />
            </IconButton>
          }
        />
      </div>
      <ErrorText error={change.error} />
      <ul aria-label="Projects" className="box">
        {projects.map((project) => {
          const { id, name, path, openedMs, isMissing } = project;
          return (
            <li key={id}>
              <Button
                className="grow"
                look="quiet"
                disabled={isMissing}
                onClick={() => (id === shown ? stay() : change.mutate(() => ipc.openProject(id)))}
                title={path ?? undefined}
              >
                <strong>{name}</strong>
                <span className="note end">
                  {isMissing
                    ? "Folder not found"
                    : id === shown
                      ? "This window"
                      : openedMs !== null && formatDay(openedMs)}
                </span>
              </Button>
              {isMissing && <Button onClick={() => setLocating(project)}>Locate</Button>}
              {path !== null && (
                <Confirm
                  isIcon
                  label="Remove"
                  note="Removes it from this list. Its files stay."
                  run={() => change.mutate(() => ipc.unregisterProject(id))}
                />
              )}
            </li>
          );
        })}
      </ul>
      <JoinedHosts />
      <Dialog
        isOpen={dialog !== null}
        onOpenChange={(isOpen) => !isOpen && close()}
        title={dialog ? DIALOGS[dialog] : ""}
      >
        {dialog === "create" && (
          <NameForm
            create={async (name) => {
              await ipc.openProject(await ipc.createProject(name));
              close();
            }}
            label="Project name"
          />
        )}
        {dialog === "register" && (
          <NameForm
            create={async (path) => {
              try {
                await register(path, false);
              } catch (reason) {
                if (!String(reason).includes(NOT_A_PROJECT)) throw reason;
                setPlain(path);
              }
              close();
            }}
            label="Project folder"
            placeholder="Full path of a folder on this PC"
            submit="Open"
          />
        )}
        {dialog === "join" && <JoinForm onJoined={close} />}
      </Dialog>
      <Dialog
        isOpen={locating !== null}
        onOpenChange={(isOpen) => !isOpen && setLocating(null)}
        title={`Locate ${locating?.name ?? ""}`}
      >
        {locating && (
          <NameForm
            create={async (path) => {
              await ipc.relocateProject(locating.id, path);
              setLocating(null);
            }}
            label="Project folder"
            placeholder={locating.path ?? undefined}
            submit="Locate"
          />
        )}
      </Dialog>
      <Dialog
        isOpen={plain !== null}
        onOpenChange={(isOpen) => !isOpen && setPlain(null)}
        title="Not a Project yet"
      >
        <p>
          <strong>
            {plain
              ?.replace(/[\\/]+$/, "")
              .split(/[\\/]/)
              .at(-1)}
          </strong>
        </p>
        <p className="note">{plain}</p>
        <ErrorText error={change.error} />
        <div className="actions">
          <Button onClick={() => setPlain(null)}>Cancel</Button>
          <Button
            disabled={change.isPending}
            look="strong"
            onClick={() =>
              plain !== null &&
              change.mutate(() => register(plain, true), { onSuccess: () => setPlain(null) })
            }
          >
            Create Project here
          </Button>
        </div>
      </Dialog>
    </>
  );
}

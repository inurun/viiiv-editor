import { DotsThreeIcon } from "@phosphor-icons/react/dist/csr/DotsThree";
import { PlusIcon } from "@phosphor-icons/react/dist/csr/Plus";
import { useValue } from "@viiiv/client";
import { englishOf, textOf, useWords, type Words } from "@viiiv/i18n";
import { use, useState } from "react";

import { useAction } from "../action";
import { projects as source } from "../host";
import { ipc, type Project } from "../ipc";
import { StayContext } from "../shell/model";
import { NameForm } from "../shell/NameForm";
import { Button, IconButton } from "../ui/Button";
import { ConfirmDialog, Dialog } from "../ui/Dialog";
import { Menu } from "../ui/Menu";
import { ErrorText } from "../ui/Notice";
import { JoinedHosts, JoinForm } from "./JoinSettings";

const DIALOGS = {
  create: (t: Words) => t.projectList.create,
  register: (t: Words) => t.projectList.openFolder,
  join: (t: Words) => t.join.another,
};
type DialogName = keyof typeof DIALOGS;

// What the Host says of a folder that has no Scripts.
const NOT_A_PROJECT = "this folder is not a Project yet";

const register = async (path: string, canMake: boolean) =>
  ipc.openProject(await ipc.registerProject(path, canMake));

export function ProjectsScreen({ shown }: { shown: string }) {
  const t = useWords();
  const projects = useValue(source) ?? [];
  const stay = use(StayContext);
  const change = useAction();
  const [dialog, setDialog] = useState<DialogName | null>(null);
  const [locating, setLocating] = useState<Project | null>(null);
  const [renaming, setRenaming] = useState<Project | null>(null);
  const [removing, setRemoving] = useState<Project | null>(null);
  // A folder that becomes a Project only if the person says so.
  const [plain, setPlain] = useState<string | null>(null);
  const close = () => setDialog(null);
  return (
    <>
      <div className="title">
        <h1>{t.projects}</h1>
        <Menu
          items={Object.entries(DIALOGS).map(([name, label]) => ({
            label: label(t),
            run: () => setDialog(name as DialogName),
          }))}
          trigger={
            <IconButton label={t.projectList.add}>
              <PlusIcon />
            </IconButton>
          }
        />
      </div>
      <ErrorText error={change.error} />
      <ul aria-label={t.projects} className="box">
        {projects.map((project) => {
          const { id, path, openedMs, isMissing } = project;
          const name = t.say(project.name);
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
                    ? t.projectList.notFound
                    : id === shown
                      ? t.projectList.thisWindow
                      : openedMs !== null && t.day(openedMs)}
                </span>
              </Button>
              {isMissing && (
                <Button onClick={() => setLocating(project)}>{t.projectList.locate}</Button>
              )}
              <Menu
                items={[
                  { label: t.projectList.renameMenu, run: () => setRenaming(project) },
                  ...(path === null
                    ? []
                    : [{ label: t.projectList.removeMenu, run: () => setRemoving(project) }]),
                ]}
                trigger={
                  <IconButton label={t.projectList.moreAbout(name)}>
                    <DotsThreeIcon />
                  </IconButton>
                }
              />
            </li>
          );
        })}
      </ul>
      <JoinedHosts />
      <Dialog
        isOpen={renaming !== null}
        onOpenChange={(isOpen) => !isOpen && setRenaming(null)}
        title={t.projectList.renameTitle}
      >
        {renaming && (
          <NameForm
            create={async (name) => {
              await ipc.renameProject(renaming.id, name);
              setRenaming(null);
            }}
            initial={t.say(renaming.name)}
            label={t.projectList.projectName}
            submit={t.rename}
          />
        )}
      </Dialog>
      <ConfirmDialog
        isOpen={removing !== null}
        label={t.remove}
        note={t.projectList.removeNote}
        onOpenChange={(isOpen) => !isOpen && setRemoving(null)}
        run={() => removing && change.mutate(() => ipc.unregisterProject(removing.id))}
        title={t.projectList.removeOf(t.say(removing?.name ?? ""))}
      />
      <Dialog
        isOpen={dialog !== null}
        onOpenChange={(isOpen) => !isOpen && close()}
        title={dialog ? DIALOGS[dialog](t) : ""}
      >
        {dialog === "create" && (
          <NameForm
            create={async (name) => {
              await ipc.openProject(await ipc.createProject(name));
              close();
            }}
            label={t.projectList.projectName}
          />
        )}
        {dialog === "register" && (
          <NameForm
            create={async (path) => {
              try {
                await register(path, false);
              } catch (reason) {
                if (!englishOf(textOf(reason)).includes(NOT_A_PROJECT)) throw reason;
                setPlain(path);
              }
              close();
            }}
            label={t.projectList.folder}
            placeholder={t.projectList.folderHint}
            submit={t.open}
          />
        )}
        {dialog === "join" && <JoinForm onJoined={close} />}
      </Dialog>
      <Dialog
        isOpen={locating !== null}
        onOpenChange={(isOpen) => !isOpen && setLocating(null)}
        title={t.projectList.locateOf(t.say(locating?.name ?? ""))}
      >
        {locating && (
          <NameForm
            create={async (path) => {
              await ipc.relocateProject(locating.id, path);
              setLocating(null);
            }}
            label={t.projectList.folder}
            placeholder={locating.path ?? undefined}
            submit={t.projectList.locate}
          />
        )}
      </Dialog>
      <Dialog
        isOpen={plain !== null}
        onOpenChange={(isOpen) => !isOpen && setPlain(null)}
        title={t.projectList.notYet}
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
          <Button onClick={() => setPlain(null)}>{t.cancel}</Button>
          <Button
            disabled={change.isPending}
            look="strong"
            onClick={() =>
              plain !== null &&
              change.mutate(() => register(plain, true), { onSuccess: () => setPlain(null) })
            }
          >
            {t.projectList.createHere}
          </Button>
        </div>
      </Dialog>
    </>
  );
}

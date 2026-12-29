import { PlusIcon } from "@phosphor-icons/react/dist/csr/Plus";
import { useValue } from "@viiiv/client";
import { use, useState } from "react";

import { useAction } from "../action";
import { projects as source } from "../host";
import { ipc } from "../ipc";
import { StayContext } from "../shell/model";
import { NameForm } from "../shell/NameForm";
import { Button, IconButton } from "../ui/Button";
import { Confirm, Dialog } from "../ui/Dialog";
import { Menu } from "../ui/Menu";
import { ErrorText } from "../ui/Notice";
import { JoinedHosts, JoinForm } from "./JoinSettings";

const DIALOGS = {
  create: "新しい Project",
  register: "フォルダを開く",
  join: "別の PC に参加",
};
type DialogName = keyof typeof DIALOGS;

export function ProjectsScreen({ shown }: { shown: string }) {
  const projects = useValue(source) ?? [];
  const stay = use(StayContext);
  const change = useAction();
  const [dialog, setDialog] = useState<DialogName | null>(null);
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
            <IconButton label="Project を増やす">
              <PlusIcon />
            </IconButton>
          }
        />
      </div>
      <ErrorText error={change.error} />
      <ul aria-label="Project の一覧" className="box">
        {projects.map(({ id, name, path }) => (
          <li key={id}>
            <Button
              className="grow"
              look="quiet"
              onClick={() => (id === shown ? stay() : change.mutate(() => ipc.openProject(id)))}
              title={path ?? undefined}
            >
              <strong>{name}</strong>
              {id === shown && <span className="note end">このウィンドウ</span>}
            </Button>
            {path !== null && (
              <Confirm
                isIcon
                label="登録を外す"
                note="一覧から外します。ファイルは残ります。"
                run={() => change.mutate(() => ipc.unregisterProject(id))}
              />
            )}
          </li>
        ))}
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
            label="Project の名前"
          />
        )}
        {dialog === "register" && (
          <NameForm
            create={async (path) => {
              await ipc.openProject(await ipc.registerProject(path));
              close();
            }}
            label="Project のフォルダ"
            placeholder="この PC のフォルダ（フルパス）"
            submit="開く"
          />
        )}
        {dialog === "join" && <JoinForm onJoined={close} />}
      </Dialog>
    </>
  );
}

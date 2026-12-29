import { PlusIcon } from "@phosphor-icons/react/dist/csr/Plus";
import { SURFACES, type Workspace } from "@viiiv/client";

import { PluginPanels, useIsDeclared, usePluginsAt } from "../plugin/PluginPanels";
import type { Session } from "../session";
import { Button } from "../ui/Button";
import { Dialog } from "../ui/Dialog";
import { Tabs } from "../ui/Tabs";

// What belongs to the whole Script. The same for a new one and for one that is there.
export function ScriptSettings({
  workspace,
  session,
  isOnline,
  isOpen,
  setIsOpen,
  getPlugins,
  initial,
  isNew = false,
}: {
  workspace: Workspace;
  session: Session | null;
  isOnline: boolean;
  isOpen: boolean;
  setIsOpen: (isOpen: boolean) => void;
  getPlugins: () => void;
  initial?: string;
  isNew?: boolean;
}) {
  const pages = usePluginsAt("settings-page") ?? [];
  const canGetPlugins = usePluginsAt("speaker-picker") !== null;
  const hasModal = useIsDeclared("modal");
  const shown = { workspace, isOnline, row: null };
  return (
    <Dialog
      head={<strong className="grow">{workspace.at.scriptId}</strong>}
      isOpen={isOpen}
      onOpenChange={setIsOpen}
      shape="panes"
      title={isNew ? "New script" : "Script settings"}
    >
      <Tabs
        initial={initial}
        isVertical
        label="Script settings"
        tabs={[
          {
            id: "speakers",
            label: "Speakers",
            content: (
              <>
                <div className="title">
                  <h2>Speakers</h2>
                  {canGetPlugins && (
                    <Button look="quiet" onClick={getPlugins}>
                      <PlusIcon />
                      Get Plugins
                    </Button>
                  )}
                </div>
                <PluginPanels {...shown} surface="speaker-picker" />
              </>
            ),
          },
          ...pages.map(({ id, name }) => ({
            id,
            label: name,
            content: (
              <>
                <h2>{name}</h2>
                <PluginPanels {...shown} only={[id]} shape="bare" surface="settings-page" />
              </>
            ),
          })),
          ...(hasModal
            ? [
                {
                  id: "modal",
                  label: SURFACES.modal,
                  content: <PluginPanels {...shown} surface="modal" />,
                },
              ]
            : []),
        ]}
      />
      {(isNew || session) && (
        <div className="actions">
          {session && <Button onClick={session.flush}>Write to file now</Button>}
          {isNew && (
            <Button look="strong" onClick={() => setIsOpen(false)}>
              Create
            </Button>
          )}
        </div>
      )}
    </Dialog>
  );
}

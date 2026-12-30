import { MagnifyingGlassIcon } from "@phosphor-icons/react/dist/csr/MagnifyingGlass";
import { PlusIcon } from "@phosphor-icons/react/dist/csr/Plus";
import { type Workspace } from "@viiiv/client";
import { useWords } from "@viiiv/i18n";
import { useState } from "react";

import { PluginPanels, useIsDeclared, usePluginsAt } from "../plugin/PluginPanels";
import type { Session } from "../session";
import { Button } from "../ui/Button";
import { Dialog } from "../ui/Dialog";
import { Tabs } from "../ui/Tabs";
import { AddSpeakers } from "./AddSpeakers";
import { useSpeakers } from "./RowList";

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
  const t = useWords();
  const pages = usePluginsAt("settings-page") ?? [];
  const canGetPlugins = usePluginsAt("speaker-picker") !== null;
  const speakers = useSpeakers();
  const [isAdding, setIsAdding] = useState(false);
  const hasModal = useIsDeclared("modal");
  const shown = { workspace, isOnline, row: null };
  return (
    <Dialog
      head={<strong className="grow">{workspace.at.scriptId}</strong>}
      isOpen={isOpen}
      onOpenChange={setIsOpen}
      shape="panes"
      title={isNew ? t.scriptPage.create : t.scriptPage.settings}
    >
      <Tabs
        initial={initial}
        isVertical
        label={t.scriptPage.settings}
        tabs={[
          {
            id: "speakers",
            label: t.speakers,
            content: (
              <>
                <div className="title">
                  <h2>{t.speakers}</h2>
                  <Button look="quiet" onClick={() => setIsAdding(true)}>
                    <MagnifyingGlassIcon />
                    {t.scriptPage.findVoices}
                  </Button>
                  {canGetPlugins && (
                    <Button look="quiet" onClick={getPlugins}>
                      <PlusIcon />
                      {t.plugin.get}
                    </Button>
                  )}
                </div>
                <PluginPanels {...shown} only={speakers} surface="speaker-picker" />
              </>
            ),
          },
          ...pages.map(({ id, name }) => ({
            id,
            label: t.say(name),
            content: (
              <>
                <h2>{t.say(name)}</h2>
                <PluginPanels {...shown} only={[id]} shape="bare" surface="settings-page" />
              </>
            ),
          })),
          ...(hasModal
            ? [
                {
                  id: "modal",
                  label: t.surfaces.modal,
                  content: <PluginPanels {...shown} surface="modal" />,
                },
              ]
            : []),
        ]}
      />
      {(isNew || session) && (
        <div className="actions">
          {session && <Button onClick={session.flush}>{t.scriptPage.writeNow}</Button>}
          {isNew && (
            <Button look="strong" onClick={() => setIsOpen(false)}>
              {t.create}
            </Button>
          )}
        </div>
      )}
      <AddSpeakers
        close={() => setIsAdding(false)}
        getPlugins={getPlugins}
        isOnline={isOnline}
        isOpen={isAdding}
        workspace={workspace}
      />
    </Dialog>
  );
}

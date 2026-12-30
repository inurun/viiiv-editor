import { PlusIcon } from "@phosphor-icons/react/dist/csr/Plus";
import { createPanels, createSelection, usePanel, type Workspace } from "@viiiv/client";
import { useWords } from "@viiiv/i18n";
import { useEffect, useEffectEvent, useState } from "react";

import { usePluginsAt } from "../plugin/PluginPanels";
import { ScriptSettings } from "../script/ScriptSettings";
import { IconButton } from "../ui/Button";
import { Dialog } from "../ui/Dialog";
import { Menu } from "../ui/Menu";
import { NameForm } from "./NameForm";

const TEMPLATES = "viiiv.templates";
const PAGE = { surface: "settings-page", row: null } as const;
const APPLY = "apply:";

// `template` is the name of one that the plugin has. Null for a Script with nothing in it.
export type Start = { template: string | null };

// Has no panels, and stays so.
const NOBODY = createPanels(createSelection(), () => {});

// The ways in which a new Script can start here. The plugin tells its templates only to an open Script.
export function useStarts(workspace: Workspace | null) {
  const t = useWords();
  const hasTemplates = usePluginsAt(PAGE.surface)?.some(({ id }) => id === TEMPLATES);
  const panels = hasTemplates && workspace ? workspace.panels : NOBODY;
  const panel = usePanel(panels, PAGE.surface, PAGE.row);
  const tree = panel?.plugins.find(({ plugin }) => plugin === TEMPLATES)?.tree ?? [];
  const names = tree.flatMap((node) =>
    node.kind === "button" && node.action.startsWith(APPLY)
      ? [node.action.slice(APPLY.length)]
      : [],
  );
  return [
    { template: null, label: t.scriptPage.blank },
    ...names.map((name) => ({ template: name, label: name })),
  ];
}

export function NewScriptMenu({
  workspace,
  create,
}: {
  workspace: Workspace | null;
  create: (start: Start) => void;
}) {
  const t = useWords();
  const starts = useStarts(workspace);
  return (
    <Menu
      items={starts.map(({ template, label }) => ({
        label,
        ...(template !== null && { group: t.scriptPage.templates }),
        run: () => create({ template }),
      }))}
      trigger={
        <IconButton label={t.scriptPage.create}>
          <PlusIcon />
        </IconButton>
      }
    />
  );
}

// A template is applied by its plugin to a Script that is there, so the name comes first.
export function NewScript({
  start,
  close,
  create,
  write,
  getPlugins,
  workspace,
  isOnline,
}: {
  // Null while no Script is being made.
  start: Start | null;
  close: () => void;
  create: (script: string) => Promise<void>;
  write: () => void;
  getPlugins: () => void;
  workspace: Workspace | null;
  isOnline: boolean;
}) {
  const t = useWords();
  const [created, setCreated] = useState<string | null>(null);

  function finish(next: () => void) {
    close();
    setCreated(null);
    next();
  }

  const isThere = created !== null && workspace?.at.scriptId === created;
  const apply = useEffectEvent(() => {
    if (start?.template != null) workspace?.act(PAGE, TEMPLATES, `${APPLY}${start.template}`);
  });
  useEffect(() => {
    if (isThere) apply();
  }, [isThere]);

  if (isThere) {
    return (
      <ScriptSettings
        getPlugins={() => finish(getPlugins)}
        isNew
        isOnline={isOnline}
        isOpen
        session={null}
        setIsOpen={() => finish(write)}
        workspace={workspace}
      />
    );
  }
  return (
    <Dialog
      isOpen={start !== null}
      onOpenChange={(isOpen) => !isOpen && finish(() => {})}
      title={
        start?.template == null ? t.scriptPage.create : t.scriptPage.createFrom(start.template)
      }
    >
      <NameForm
        create={async (name) => {
          await create(name);
          setCreated(name);
        }}
        label={t.name}
      />
    </Dialog>
  );
}

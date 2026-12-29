import { PlusIcon } from "@phosphor-icons/react/dist/csr/Plus";
import type { Workspace } from "@viiiv/client";
import { useState } from "react";

import { usePluginsAt } from "../plugin/PluginPanels";
import { ScriptSettings } from "../script/ScriptSettings";
import { IconButton } from "../ui/Button";
import { Dialog } from "../ui/Dialog";
import { Menu } from "../ui/Menu";
import { NameForm } from "./NameForm";

const TEMPLATES = "viiiv.templates";

export type Start = "empty" | "template";

const STARTS: Record<Start, string> = {
  empty: "空の Script",
  template: "テンプレートから",
};

// The ways in which a new Script can start here.
export function useStarts() {
  const plugins = usePluginsAt("settings-page");
  const starts: Start[] = plugins?.some(({ id }) => id === TEMPLATES)
    ? ["empty", "template"]
    : ["empty"];
  return starts.map((start) => ({ start, label: STARTS[start] }));
}

export function NewScriptMenu({ create }: { create: (start: Start) => void }) {
  const starts = useStarts();
  return (
    <Menu
      items={starts.map(({ start, label }) => ({ label, run: () => create(start) }))}
      trigger={
        <IconButton label="新しい Script">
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
  const [created, setCreated] = useState<string | null>(null);

  function finish(next: () => void) {
    close();
    setCreated(null);
    next();
  }

  if (created !== null && workspace?.at.scriptId === created) {
    return (
      <ScriptSettings
        getPlugins={() => finish(getPlugins)}
        initial={start === "template" ? TEMPLATES : undefined}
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
      title="新しい Script"
    >
      <NameForm
        create={async (name) => {
          await create(name);
          setCreated(name);
        }}
        label="Script の名前"
      />
    </Dialog>
  );
}

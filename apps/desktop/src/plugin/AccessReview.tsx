import {
  COMMAND_WARNING,
  describe,
  runsCommand,
  THIRD_PARTY_WARNING,
  tierOf,
  type Plugin,
} from "@viiiv/client";
import type { ComponentProps } from "react";

import { useAction } from "../action";
import { useHost } from "../host";
import { Button } from "../ui/Button";
import { Dialog } from "../ui/Dialog";
import { ErrorText } from "../ui/Notice";

export const capabilitiesOf = (capabilities: Plugin["pending"], endpoints: Plugin["endpoints"]) => (
  <ul className="box">
    {capabilities.map((capability) => (
      <li key={JSON.stringify(capability)}>{describe(capability, endpoints)}</li>
    ))}
  </ul>
);

export function AccessDialog({
  plugin,
  ...dialog
}: { plugin: Plugin } & Pick<
  ComponentProps<typeof Dialog>,
  "trigger" | "isOpen" | "onOpenChange"
>) {
  const { id, name, version, tier, pending, endpoints } = plugin;
  const { manager } = useHost();
  const approve = useAction();
  return (
    <Dialog title={`${name} の許可`} {...dialog}>
      <p className="note">
        {tierOf(plugin)}・{version}
      </p>
      {tier === "third-party" && <p className="warning">{THIRD_PARTY_WARNING}</p>}
      <p>この Plugin は、次のことを求めています。</p>
      {capabilitiesOf(pending, endpoints)}
      {runsCommand(pending) && <p role="alert">{COMMAND_WARNING}</p>}
      <p className="note">許可は台本のある PC に保存され、あとから取り消せます。</p>
      <ErrorText error={approve.error} />
      <div className="actions">
        <Button
          disabled={approve.isPending}
          look="strong"
          onClick={() => approve.mutate(() => manager.approve(id, pending))}
        >
          許可する
        </Button>
      </div>
    </Dialog>
  );
}

// Goes away as soon as nothing is asked for anymore.
export function AccessReview({ plugin }: { plugin: Plugin }) {
  if (!plugin.isEnabled || plugin.pending.length === 0) return null;
  return (
    <div className="access">
      <span className="note">許可が必要です</span>
      <AccessDialog plugin={plugin} trigger={<Button>許可を確認</Button>} />
    </div>
  );
}

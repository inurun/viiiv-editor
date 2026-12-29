import {
  COMMAND_WARNING,
  partsOf,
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
  <ul className="box parts">
    {capabilities.map((capability) => {
      const { verb, target, detail } = partsOf(capability, endpoints);
      return (
        <li className="part" key={JSON.stringify(capability)}>
          <span className="note">{verb}</span>
          <span className="grow">
            {target}
            {detail && <span className="note">{detail}</span>}
          </span>
        </li>
      );
    })}
  </ul>
);

export function AccessDialog({
  plugin,
  ...dialog
}: { plugin: Plugin } & Pick<
  ComponentProps<typeof Dialog>,
  "trigger" | "isOpen" | "onOpenChange"
>) {
  const { id, name, version, tier, approved, pending, endpoints } = plugin;
  const { manager } = useHost();
  const approve = useAction();
  return (
    <Dialog title={name} {...dialog}>
      <p className="note">
        {tierOf(plugin)} · {version}
      </p>
      {tier === "third-party" && <p className="warning">{THIRD_PARTY_WARNING}</p>}
      <h3>{approved.length > 0 ? "New access" : "Access"}</h3>
      {capabilitiesOf(pending, endpoints)}
      {runsCommand(pending) && <p role="alert">{COMMAND_WARNING}</p>}
      <p className="note">Saved on the PC. You can revoke it later.</p>
      <ErrorText error={approve.error} />
      <div className="actions">
        <Button
          disabled={approve.isPending}
          look="strong"
          onClick={() => approve.mutate(() => manager.approve(id, pending))}
        >
          Allow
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
      <span className="note">Needs access</span>
      <AccessDialog plugin={plugin} trigger={<Button>Review access</Button>} />
    </div>
  );
}

import { partsOf, runsCommand, tierOf, type Plugin } from "@viiiv/client";
import { useWords } from "@viiiv/i18n";
import type { ComponentProps } from "react";

import { useAction } from "../action";
import { useHost } from "../host";
import { Button } from "../ui/Button";
import { Dialog } from "../ui/Dialog";
import { ErrorText } from "../ui/Notice";

export const Capabilities = ({
  capabilities,
  endpoints,
}: {
  capabilities: Plugin["pending"];
  endpoints: Plugin["endpoints"];
}) => {
  const t = useWords();
  return (
    <ul className="box parts">
      {capabilities.map((capability) => {
        const { verb, target, detail } = partsOf(t, capability, endpoints);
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
};

export function AccessDialog({
  plugin,
  isUpdated = false,
  ...dialog
}: { plugin: Plugin; isUpdated?: boolean } & Pick<
  ComponentProps<typeof Dialog>,
  "trigger" | "isOpen" | "onOpenChange"
>) {
  const t = useWords();
  const { id, name, version, tier, approved, pending, endpoints } = plugin;
  const { manager } = useHost();
  const approve = useAction();
  const allow = () =>
    approve.mutate(async () => {
      await manager.approve(id, pending);
      dialog.onOpenChange?.(false);
    });
  return (
    <Dialog title={t.say(name)} {...dialog}>
      <p className="note">
        {tierOf(t, plugin)} · {version}
      </p>
      {tier === "third-party" && <p className="warning">{t.shop.thirdPartyWarning}</p>}
      {isUpdated && <p>{t.access.updatedNote}</p>}
      <h3>{isUpdated || approved.length > 0 ? t.access.titleNew : t.access.title}</h3>
      <Capabilities capabilities={pending} endpoints={endpoints} />
      {runsCommand(pending) && <p role="alert">{t.access.commandWarning}</p>}
      {approved.length > 0 && (
        <>
          <h3>{t.access.allowedBefore}</h3>
          <Capabilities capabilities={approved} endpoints={endpoints} />
        </>
      )}
      <p className="note">{t.access.savedNote}</p>
      <ErrorText error={approve.error} />
      <div className="actions">
        <Button disabled={approve.isPending} look="strong" onClick={allow}>
          {t.access.allow}
        </Button>
      </div>
    </Dialog>
  );
}

// Goes away as soon as nothing is asked for anymore.
export function AccessReview({ plugin }: { plugin: Plugin }) {
  const t = useWords();
  if (!plugin.isEnabled || plugin.pending.length === 0) return null;
  return (
    <div className="access">
      <span className="note">{t.access.needed}</span>
      <AccessDialog plugin={plugin} trigger={<Button>{t.access.review}</Button>} />
    </div>
  );
}

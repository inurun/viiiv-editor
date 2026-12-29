import { CaretLeftIcon } from "@phosphor-icons/react/dist/csr/CaretLeft";
import {
  describeMove,
  REMOVAL_NOTE,
  SURFACES,
  tierOf,
  useValue,
  type Plugin,
  type Workspace,
} from "@viiiv/client";
import { useState } from "react";

import { useAction } from "../action";
import { useHost } from "../host";
import { AccessReview, capabilitiesOf } from "../plugin/AccessReview";
import { PluginPanels } from "../plugin/PluginPanels";
import { Button } from "../ui/Button";
import { Confirm } from "../ui/Dialog";
import { TextField } from "../ui/Field";
import { EmptyState, ErrorText } from "../ui/Notice";
import { Switch } from "../ui/Switch";
import { PluginArt } from "./PluginArt";
import { InstallButton, isAbout } from "./StoreScreen";

type Props = {
  // What a plugin shows about itself still needs a Script to act in.
  workspace: Workspace | null;
  isOnline: boolean;
};

export function PluginsScreen({ query, ...props }: Props & { query: string }) {
  const store = useValue(useHost().store);
  const [shown, setShown] = useState<string | null>(null);
  const plugin = store?.plugins.find(({ id }) => id === shown);
  if (!store) return <EmptyState title="Only an owner of the PC can manage Plugins" />;
  if (plugin) return <PluginDetail back={() => setShown(null)} plugin={plugin} {...props} />;
  const found = store.plugins.filter((it) => isAbout(it, query));
  if (found.length === 0) return <EmptyState title="Nothing found" />;
  return (
    <ul aria-label="Installed Plugins" className="box">
      {found.map((it) => (
        <PluginRow key={it.id} plugin={it} show={() => setShown(it.id)} />
      ))}
    </ul>
  );
}

function EnableSwitch({
  plugin: { id, isEnabled },
  isLabelHidden,
}: {
  plugin: Plugin;
  isLabelHidden?: boolean;
}) {
  const { manager } = useHost();
  const change = useAction();
  return (
    <>
      <Switch
        isDisabled={change.isPending}
        isLabelHidden={isLabelHidden}
        isOn={isEnabled}
        label="Enabled"
        onChange={(isOn) => change.mutate(() => manager.enable(id, isOn))}
      />
      <ErrorText error={change.error} />
    </>
  );
}

const PluginRow = ({ plugin, show }: { plugin: Plugin; show: () => void }) => (
  <li aria-label={plugin.id}>
    <PluginArt name={plugin.name} size="small" />
    <Button className="grow" look="quiet" onClick={show}>
      <strong>{plugin.name}</strong>
      <span className="note">{plugin.description}</span>
    </Button>
    <AccessReview plugin={plugin} />
    {plugin.update && <InstallButton label="Update" offer={plugin.update} />}
    <EnableSwitch isLabelHidden plugin={plugin} />
  </li>
);

function PluginDetail({
  plugin,
  back,
  workspace,
  isOnline,
}: Props & { plugin: Plugin; back: () => void }) {
  const { id, name, description, version, tier, surfaces, isEnabled } = plugin;
  const { approved, pending, endpoints, update, movedTo } = plugin;
  const { manager } = useHost();
  const change = useAction();
  return (
    <article aria-label={id}>
      <Button look="quiet" onClick={back}>
        <CaretLeftIcon />
        Plugins
      </Button>
      <PluginArt name={name} size="large" />
      <div className="title">
        <div className="grow">
          <h2>{name}</h2>
          <p className="note">
            {description && `${description} · `}
            {tierOf(plugin)}
          </p>
        </div>
        {update && <InstallButton label={`Update to ${update.version}`} offer={update} />}
      </div>
      {movedTo && <p>{describeMove(movedTo)}</p>}
      <ErrorText error={change.error} />

      <ul className="box">
        <li>
          <EnableSwitch plugin={plugin} />
        </li>
        <li>
          <span className="grow">Adds</span>
          <span className="note">{surfaces.map((surface) => SURFACES[surface]).join(", ")}</span>
        </li>
        {isEnabled && pending.length > 0 && (
          <li>
            <span className="grow">Waiting for access</span>
            <AccessReview plugin={plugin} />
          </li>
        )}
        <li>
          <span className="grow">Access</span>
          {approved.length === 0 && <span className="note">None</span>}
          {approved.length > 0 && (
            <Button onClick={() => change.mutate(() => manager.revoke(id))}>Revoke</Button>
          )}
          {approved.length > 0 && capabilitiesOf(approved, endpoints)}
        </li>
        {isEnabled &&
          endpoints.map(({ name: endpoint, origin, declared }) => (
            // An uncontrolled field shows the origin that the Host made of the input.
            <li key={`${endpoint} ${origin}`}>
              <span className="grow">Address ({endpoint})</span>
              <form
                onSubmit={(event) => {
                  event.preventDefault();
                  const input = String(new FormData(event.currentTarget).get("origin")).trim();
                  change.mutate(() => manager.setOrigin(id, endpoint, input === "" ? null : input));
                }}
              >
                <TextField
                  defaultValue={origin}
                  end={<Button type="submit">Change</Button>}
                  isLabelHidden
                  label={endpoint}
                  name="origin"
                  placeholder={declared}
                />
              </form>
            </li>
          ))}
        <li>
          <span className="grow">Version</span>
          <span className="note">{version}</span>
        </li>
        <li>
          <span className="grow">ID</span>
          <span className="note">{id}</span>
        </li>
        {tier !== "built-in" && (
          <li>
            <span className="grow" />
            <Confirm
              isBusy={change.isPending}
              label="Remove"
              note={REMOVAL_NOTE}
              run={() => change.mutate(() => manager.remove(id))}
            />
          </li>
        )}
      </ul>

      {isEnabled && surfaces.includes("plugin-page") && (
        <>
          <h3>Options</h3>
          {workspace ? (
            <PluginPanels
              isOnline={isOnline}
              only={[id]}
              row={null}
              shape="bare"
              surface="plugin-page"
              workspace={workspace}
            />
          ) : (
            <p className="note">Open a script to see them</p>
          )}
        </>
      )}
    </article>
  );
}

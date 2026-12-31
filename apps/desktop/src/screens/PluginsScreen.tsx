import { CaretLeftIcon } from "@phosphor-icons/react/dist/csr/CaretLeft";
import {
  tierOf,
  useAsking,
  useValue,
  type Endpoint,
  type Login,
  type Offer,
  type Plugin,
  type Workspace,
} from "@viiiv/client";
import { useWords } from "@viiiv/i18n";
import { useState } from "react";

import { useAction } from "../action";
import { useHost } from "../host";
import { AccessDialog, AccessReview, Capabilities } from "../plugin/AccessReview";
import { PluginPanels } from "../plugin/PluginPanels";
import { Button } from "../ui/Button";
import { Confirm } from "../ui/Dialog";
import { TextField } from "../ui/Field";
import { EmptyState, ErrorText } from "../ui/Notice";
import { Switch } from "../ui/Switch";
import { CatalogStatus } from "./CatalogStatus";
import { PluginArt } from "./PluginArt";
import { InstallButton, isAbout, labelsOf } from "./StoreScreen";

type Props = {
  // What a plugin shows about itself still needs a Script to act in.
  workspace: Workspace | null;
  isOnline: boolean;
};

export function PluginsScreen({ query, ...props }: Props & { query: string }) {
  const t = useWords();
  const store = useValue(useHost().store);
  const [shown, setShown] = useState<string | null>(null);
  const { asking, ask, finish } = useAsking(store?.plugins);
  const onUpdated = (update: Offer) => ask(update, true);
  const plugin = store?.plugins.find(({ id }) => id === shown);
  if (!store) return <EmptyState title={t.shop.onlyOwnersManage} />;
  const access = asking && <AccessDialog isOpen isUpdated onOpenChange={finish} plugin={asking} />;
  if (plugin) {
    return (
      <>
        {access}
        <PluginDetail
          back={() => setShown(null)}
          onUpdated={onUpdated}
          plugin={plugin}
          {...props}
        />
      </>
    );
  }
  const found = store.plugins.filter((it) => isAbout(t, it, query));
  return (
    <>
      {access}
      <div className="title">
        <CatalogStatus store={store} />
      </div>
      {found.length === 0 && <EmptyState title={t.nothingFound} />}
      {found.length > 0 && (
        <ul aria-label={t.plugin.installedList} className="box">
          {found.map((it) => (
            <PluginRow key={it.id} onUpdated={onUpdated} plugin={it} show={() => setShown(it.id)} />
          ))}
        </ul>
      )}
    </>
  );
}

function EnableSwitch({
  plugin: { id, isEnabled },
  isLabelHidden,
}: {
  plugin: Plugin;
  isLabelHidden?: boolean;
}) {
  const t = useWords();
  const { manager } = useHost();
  const change = useAction();
  return (
    <>
      <Switch
        isDisabled={change.isPending}
        isLabelHidden={isLabelHidden}
        isOn={isEnabled}
        label={t.plugin.enabled}
        onChange={(isOn) => change.mutate(() => manager.enable(id, isOn))}
      />
      <ErrorText error={change.error} />
    </>
  );
}

const PluginRow = ({
  plugin,
  show,
  onUpdated,
}: {
  plugin: Plugin;
  show: () => void;
  onUpdated: (update: Offer) => void;
}) => {
  const t = useWords();
  return (
    <li aria-label={plugin.id}>
      <PluginArt name={t.say(plugin.name)} size="small" />
      <Button className="grow" look="quiet" onClick={show}>
        <strong>{t.say(plugin.name)}</strong>
        <span className="note">{t.say(plugin.description)}</span>
      </Button>
      <AccessReview plugin={plugin} />
      {plugin.update && (
        <InstallButton
          label={t.updateTo(plugin.update.version)}
          offer={plugin.update}
          onInstalled={onUpdated}
        />
      )}
      <EnableSwitch isLabelHidden plugin={plugin} />
    </li>
  );
};

function PluginDetail({
  plugin,
  back,
  onUpdated,
  workspace,
  isOnline,
}: Props & { plugin: Plugin; back: () => void; onUpdated: (update: Offer) => void }) {
  const t = useWords();
  const { id, version, tier, surfaces, isEnabled } = plugin;
  const [name, description] = [t.say(plugin.name), t.say(plugin.description)];
  const { approved, pending, endpoints, programs, update, movedTo } = plugin;
  const { manager } = useHost();
  const change = useAction();
  return (
    <article aria-label={id}>
      <Button look="quiet" onClick={back}>
        <CaretLeftIcon />
        {t.plugins}
      </Button>
      <PluginArt name={name} size="large" />
      <div className="title">
        <div className="grow">
          <h2>{name}</h2>
          <p className="note">
            {description && `${description} · `}
            {tierOf(t, plugin)}
          </p>
        </div>
        {update && (
          <InstallButton
            label={t.updateTo(update.version)}
            offer={update}
            onInstalled={onUpdated}
          />
        )}
      </div>
      {movedTo && <p>{t.shop.moved(t.tiers[movedTo])}</p>}
      <ErrorText error={change.error} />

      <ul className="box">
        <li>
          <EnableSwitch plugin={plugin} />
        </li>
        <li>
          <span className="grow">{t.plugin.adds}</span>
          <span className="note">{labelsOf(t, surfaces)}</span>
        </li>
        {isEnabled && pending.length > 0 && (
          <li>
            <span className="grow">{t.access.waiting}</span>
            <AccessReview plugin={plugin} />
          </li>
        )}
        <li>
          <span className="grow">{t.access.title}</span>
          {approved.length === 0 && <span className="note">{t.none}</span>}
          {approved.length > 0 && (
            <Button onClick={() => change.mutate(() => manager.revoke(id))}>
              {t.access.revoke}
            </Button>
          )}
          {approved.length > 0 && <Capabilities capabilities={approved} plugin={plugin} />}
        </li>
        {isEnabled &&
          endpoints.map(({ name: endpoint, origin, declared }) => (
            // An uncontrolled field shows the origin that the Host made of the input.
            <li key={`${endpoint} ${origin}`}>
              <span className="grow">{t.plugin.address(endpoint)}</span>
              <form
                onSubmit={(event) => {
                  event.preventDefault();
                  const input = String(new FormData(event.currentTarget).get("origin")).trim();
                  change.mutate(() => manager.setOrigin(id, endpoint, input === "" ? null : input));
                }}
              >
                <TextField
                  defaultValue={origin}
                  end={<Button type="submit">{t.change}</Button>}
                  isLabelHidden
                  label={endpoint}
                  name="origin"
                  placeholder={declared}
                />
              </form>
            </li>
          ))}
        {isEnabled &&
          programs.map(({ name: program, usual, chosen }) => (
            <li key={`${program} ${chosen}`}>
              <span className="grow">{t.plugin.program(program)}</span>
              <form
                onSubmit={(event) => {
                  event.preventDefault();
                  const input = String(new FormData(event.currentTarget).get("program")).trim();
                  change.mutate(() => manager.setProgram(id, program, input === "" ? null : input));
                }}
              >
                <TextField
                  defaultValue={chosen ?? ""}
                  end={<Button type="submit">{t.change}</Button>}
                  isLabelHidden
                  label={t.plugin.program(program)}
                  name="program"
                  placeholder={usual ?? t.plugin.programHint}
                  spellCheck={false}
                />
              </form>
            </li>
          ))}
        {isEnabled &&
          endpoints.map((endpoint) => (
            <LoginItem
              endpoint={endpoint}
              key={`login ${endpoint.name} ${endpoint.origin}`}
              set={(login) => manager.setLogin(id, endpoint.name, login)}
            />
          ))}
        <li>
          <span className="grow">{t.version}</span>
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
              label={t.remove}
              note={t.shop.removalNote}
              run={() => change.mutate(() => manager.remove(id))}
            />
          </li>
        )}
      </ul>

      {isEnabled && surfaces.includes("plugin-page") && (
        <>
          <h3>{t.plugin.options}</h3>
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
            <p className="note">{t.plugin.openScriptForOptions}</p>
          )}
        </>
      )}
    </article>
  );
}

// Uncontrolled, so that the password is kept nowhere here.
function LoginItem({
  endpoint: { name, origin, login },
  set,
}: {
  endpoint: Endpoint;
  set: (login: Login | null) => Promise<void>;
}) {
  const t = useWords();
  const change = useAction();
  if (!login) return null;
  const { user } = login;
  return (
    <li>
      <span className="grow">
        {t.plugin.login(name)}
        <span className="note">
          {user !== null && `${t.plugin.loginSet(user)} `}
          {t.plugin.loginNote(origin)}
        </span>
      </span>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          const form = event.currentTarget;
          const input = new FormData(form);
          const given = {
            user: String(input.get("user")).trim(),
            password: String(input.get("password")),
          };
          change.mutate(() => set(given).then(() => form.reset()));
        }}
      >
        <TextField
          defaultValue={user ?? ""}
          key={user}
          label={t.plugin.user}
          name="user"
          required
          spellCheck={false}
        />
        <TextField label={t.plugin.password} name="password" required type="password" />
        <Button disabled={change.isPending} type="submit">
          {t.change}
        </Button>
        {user !== null && (
          <Button disabled={change.isPending} onClick={() => change.mutate(() => set(null))}>
            {t.plugin.forgetLogin}
          </Button>
        )}
        <ErrorText error={change.error} />
      </form>
    </li>
  );
}

import { CheckIcon } from "@phosphor-icons/react/dist/csr/Check";
import { PlusIcon } from "@phosphor-icons/react/dist/csr/Plus";
import { initialOf, PICKER, useCasting, type Workspace } from "@viiiv/client";
import { useWords } from "@viiiv/i18n";

import { useAction } from "../action";
import { PluginBody, usePluginNames, usePluginsAt } from "../plugin/PluginPanels";
import { Button } from "../ui/Button";
import { Dialog } from "../ui/Dialog";
import { TextField } from "../ui/Field";
import { EmptyState, ErrorText } from "../ui/Notice";
import { Choice } from "../ui/ToggleGroup";

type Props = { workspace: Workspace; isOnline: boolean; close: () => void; getPlugins: () => void };

export const AddSpeakers = ({ isOpen, ...props }: Props & { isOpen: boolean }) => {
  const t = useWords();
  return (
    <Dialog
      isOpen={isOpen}
      onOpenChange={(open) => !open && props.close()}
      shape="wide"
      title={t.cast.addTitle}
    >
      <Picker {...props} />
    </Dialog>
  );
};

function Picker({ workspace, isOnline, close, getPlugins }: Props) {
  const t = useWords();
  const casting = useCasting(workspace, () => crypto.randomUUID());
  const { view, query, from, rows, count } = casting;
  const names = usePluginNames();
  const canGetPlugins = usePluginsAt(PICKER.surface) !== null;
  const { mutate, error, isPending } = useAction();
  if (!view) return <p className="note">{t.loading}</p>;

  const add = () =>
    mutate(async () => {
      await casting.add();
      close();
    });

  return (
    <>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          casting.pickFirst();
        }}
      >
        <TextField
          isLabelHidden
          label={t.cast.searchOrName}
          onValueChange={casting.setQuery}
          placeholder={t.cast.searchOrName}
          value={query}
        />
      </form>
      <div className="title">
        <Choice
          label={t.surfaces["plugin-page"]}
          onChange={(value) => casting.setFrom(value === "all" ? null : value)}
          options={[
            { value: "all", label: t.all },
            ...casting.sources.map(({ plugin }) => ({
              value: plugin,
              label: names.get(plugin) ?? plugin,
            })),
          ]}
          value={from ?? "all"}
        />
        {canGetPlugins && (
          <Button className="end" look="quiet" onClick={getPlugins}>
            <PlusIcon />
            {t.plugin.get}
          </Button>
        )}
      </div>
      <div className="voices">
        {rows.length === 0 && (
          <EmptyState title={casting.hasVoices ? t.nothingFound : t.cast.noVoices}>
            <p className="note">{t.cast.noVoicesNote}</p>
          </EmptyState>
        )}
        <ul aria-label={t.cast.voices}>
          {rows.map(({ key, pick, isPicked }) => (
            <li key={key}>
              <button
                aria-pressed={isPicked}
                className="voice"
                onClick={() => casting.toggle(pick)}
                type="button"
              >
                <span aria-hidden className="avatar">
                  {isPicked ? <CheckIcon /> : initialOf(pick.name)}
                </span>
                <span className="grow">{pick.name}</span>
                <span className="note">
                  {pick.plugin === null ? t.cast.nameOnly : (names.get(pick.plugin) ?? pick.plugin)}
                </span>
              </button>
            </li>
          ))}
        </ul>
        {casting.others.map((source) => (
          <section key={source.plugin}>
            {casting.others.length > 1 && <h3>{names.get(source.plugin) ?? source.plugin}</h3>}
            <PluginBody shown={source} view={view} workspace={workspace} />
          </section>
        ))}
      </div>
      <ErrorText error={error} />
      <div className="actions">
        <Button disabled={!isOnline || !casting.canAdd || isPending} look="strong" onClick={add}>
          {t.addCount(count)}
        </Button>
      </div>
    </>
  );
}

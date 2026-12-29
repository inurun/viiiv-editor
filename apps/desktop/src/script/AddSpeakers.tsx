import { CheckIcon } from "@phosphor-icons/react/dist/csr/Check";
import { PlusIcon } from "@phosphor-icons/react/dist/csr/Plus";
import { usePanel, type Workspace } from "@viiiv/client";
import { useState } from "react";

import { useAction } from "../action";
import { PluginBody, usePluginNames, usePluginsAt } from "../plugin/PluginPanels";
import { Button } from "../ui/Button";
import { Dialog } from "../ui/Dialog";
import { TextField } from "../ui/Field";
import { initialOf } from "../ui/Initial";
import { EmptyState, ErrorText } from "../ui/Notice";
import { Choice } from "../ui/ToggleGroup";
import {
  addSpeakers,
  castIn,
  newSpeakerId,
  PICKER,
  voicesIn,
  withoutVoices,
  type Voice,
} from "./speakers";

// Without a voice there is only the name that a person has typed.
type Pick = Voice | { plugin: null; value: string; name: string };

const keyOf = ({ plugin, value }: Pick) => `${plugin} ${value}`;

type Props = { workspace: Workspace; isOnline: boolean; close: () => void; getPlugins: () => void };

export const AddSpeakers = ({ isOpen, ...props }: Props & { isOpen: boolean }) => (
  <Dialog
    isOpen={isOpen}
    onOpenChange={(open) => !open && props.close()}
    shape="wide"
    title="Add speakers"
  >
    <Picker {...props} />
  </Dialog>
);

function Picker({ workspace, isOnline, close, getPlugins }: Props) {
  const panel = usePanel(workspace.panels, PICKER.surface, PICKER.row);
  const names = usePluginNames();
  const canGetPlugins = usePluginsAt(PICKER.surface) !== null;
  const [query, setQuery] = useState("");
  const [from, setFrom] = useState("all");
  const [picks, setPicks] = useState<readonly Pick[]>([]);
  const { mutate, error, isPending } = useAction();
  if (!panel) return <p className="note">Loading…</p>;

  const cast = castIn(panel);
  const sources = panel.plugins.filter(
    ({ plugin, tree }) => plugin !== cast?.plugin && tree !== null,
  );
  const shown = sources.filter(({ plugin }) => from === "all" || plugin === from);
  const name = query.trim();
  const wanted = name.toLowerCase();
  const voices = shown.flatMap(({ plugin, tree }) => voicesIn(plugin, tree));
  const found = voices.filter((voice) => voice.name.toLowerCase().includes(wanted));
  const typed: Pick[] = name === "" ? [] : [{ plugin: null, value: name, name }];
  const isTyped = (pick: Pick) => pick.plugin === null && pick.name === name;
  // A name that was picked stays, since no list has it.
  const plain = [...picks.filter((pick) => pick.plugin === null && !isTyped(pick)), ...typed];
  const rows: Pick[] = [...found, ...plain];
  const picked = new Set(picks.map(keyOf));

  const toggle = (pick: Pick) =>
    setPicks(
      picked.has(keyOf(pick))
        ? picks.filter((other) => keyOf(other) !== keyOf(pick))
        : [...picks, pick],
    );
  const add = () =>
    mutate(async () => {
      if (!cast) return;
      const added = picks.map(({ plugin, value, name: called }) => ({
        id: newSpeakerId(),
        name: called,
        ...(plugin !== null && { voices: { [plugin]: value } }),
      }));
      await addSpeakers(workspace, cast.plugin, added);
      close();
    });

  return (
    <>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          const [first] = rows;
          if (name === "" || !first) return;
          if (!picked.has(keyOf(first))) toggle(first);
          setQuery("");
        }}
      >
        <TextField
          isLabelHidden
          label="Search or name"
          onChange={(event) => setQuery(event.target.value)}
          placeholder="Search or name"
          value={query}
        />
      </form>
      <div className="title">
        <Choice
          label="Plugin"
          onChange={setFrom}
          options={[
            { value: "all", label: "All" },
            ...sources.map(({ plugin }) => ({ value: plugin, label: names.get(plugin) ?? plugin })),
          ]}
          value={from}
        />
        {canGetPlugins && (
          <Button className="end" look="quiet" onClick={getPlugins}>
            <PlusIcon />
            Get Plugins
          </Button>
        )}
      </div>
      <div className="voices">
        {rows.length === 0 && (
          <EmptyState title={voices.length === 0 ? "No voices yet" : "Nothing found"}>
            <p className="note">Type a name to add a speaker without a voice.</p>
          </EmptyState>
        )}
        <ul aria-label="Voices">
          {rows.map((pick) => (
            <li key={keyOf(pick)}>
              <button
                aria-pressed={picked.has(keyOf(pick))}
                className="voice"
                onClick={() => toggle(pick)}
                type="button"
              >
                <span aria-hidden className="avatar">
                  {picked.has(keyOf(pick)) ? <CheckIcon /> : initialOf(pick.name)}
                </span>
                <span className="grow">{pick.name}</span>
                <span className="note">
                  {pick.plugin === null ? "Name only" : (names.get(pick.plugin) ?? pick.plugin)}
                </span>
              </button>
            </li>
          ))}
        </ul>
        {shown.map((source) => (
          <PluginBody
            key={source.plugin}
            shown={{ ...source, tree: withoutVoices(source.tree!) }}
            view={panel.view}
            workspace={workspace}
          />
        ))}
      </div>
      <ErrorText error={error} />
      <div className="actions">
        <Button
          disabled={!isOnline || !cast || picks.length === 0 || isPending}
          look="strong"
          onClick={add}
        >
          Add {picks.length}
        </Button>
      </div>
    </>
  );
}

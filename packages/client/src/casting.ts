import { useState } from "react";

import { usePanel } from "./hooks.ts";
import {
  addSpeakers,
  castIn,
  PICKER,
  speakerId,
  voicesIn,
  withoutVoices,
  type Voice,
} from "./speakers.ts";
import type { Workspace } from "./workspace.ts";

// Without a voice there is only the name that a person has typed.
export type CastPick = Voice | { plugin: null; value: string; name: string };

const keyOf = ({ plugin, value }: CastPick) => `${plugin} ${value}`;

// What a person looks for and marks before it becomes speakers of the Script.
export function useCasting(workspace: Workspace, uuid: () => string) {
  const panel = usePanel(workspace.panels, PICKER.surface, PICKER.row);
  const [query, setQuery] = useState("");
  // The plugin that is looked at. Null for all of them.
  const [from, setFrom] = useState<string | null>(null);
  const [picks, setPicks] = useState<readonly CastPick[]>([]);

  const cast = castIn(panel);
  const sources =
    panel?.plugins.filter(({ plugin, tree }) => plugin !== cast?.plugin && tree !== null) ?? [];
  const shown = sources.filter(({ plugin }) => from === null || plugin === from);
  const name = query.trim();
  const wanted = name.toLowerCase();
  const voices = shown.flatMap(({ plugin, tree }) => voicesIn(plugin, tree));
  const found = voices.filter((voice) => voice.name.toLowerCase().includes(wanted));
  const typed: CastPick[] = name === "" ? [] : [{ plugin: null, value: name, name }];
  const isTyped = (pick: CastPick) => pick.plugin === null && pick.name === name;
  // A name that was picked stays, since no list has it.
  const plain = [...picks.filter((pick) => pick.plugin === null && !isTyped(pick)), ...typed];
  const picked = new Set(picks.map(keyOf));
  const rows = [...found, ...plain].map((pick) => ({
    key: keyOf(pick),
    pick,
    isPicked: picked.has(keyOf(pick)),
  }));

  const toggle = (pick: CastPick) =>
    setPicks(
      picked.has(keyOf(pick))
        ? picks.filter((other) => keyOf(other) !== keyOf(pick))
        : [...picks, pick],
    );

  return {
    // Null until the Host has told.
    view: panel?.view ?? null,
    query,
    setQuery,
    from,
    setFrom,
    sources,
    // What the plugins show besides their voices.
    others: shown.map((source) => ({ ...source, tree: withoutVoices(source.tree!) })),
    hasVoices: voices.length > 0,
    rows,
    toggle,
    // Takes the best match for what is typed.
    pickFirst() {
      const [best] = [...found, ...typed];
      if (name === "" || !best) return;
      if (!picked.has(keyOf(best))) toggle(best);
      setQuery("");
    },
    count: picks.length,
    canAdd: cast !== null && picks.length > 0,
    // Throws why the plugin refused.
    async add() {
      if (!cast) return;
      const added = picks.map(({ plugin, value, name: called }) => ({
        id: speakerId(uuid()),
        name: called,
        ...(plugin !== null && { voices: { [plugin]: value } }),
      }));
      await addSpeakers(workspace, cast.plugin, added);
    },
  };
}

import { useState } from "react";

import { usePanel } from "./hooks.ts";
import type { Kind } from "./panel.ts";
import { addSpeakers, castIn, PICKER, speakerId, type Cast } from "./speakers.ts";
import type { Workspace } from "./workspace.ts";
import type { Entry } from "./writer.ts";

// `said` is the text without the name in front of it.
export type Pasted = { kind: Kind; text: string; name?: string; said?: string };

const HEADING = /^#{1,6}\s+(.+)$/;
const NAMED = [
  /^([^\s:：「」\t][^:：「」\t]{0,19})[:：]\s*(?!\/\/)(.+)$/,
  /^([^\s:：「」\t][^:：「」\t]{0,19})「(.+)」$/,
  /^([^\s:：「」\t][^:：「」\t]{0,19})\t\s*(.+)$/,
];
const IS_NUMBER = /^[\d\s.,-]+$/;

export function parsePasted(text: string): Pasted[] {
  return text
    .split(/\r\n|\r|\n/)
    .map((line) => line.trim())
    .filter((line) => line !== "")
    .map((line) => {
      const [, heading] = HEADING.exec(line) ?? [];
      if (heading !== undefined) return { kind: "section", text: heading };
      for (const pattern of NAMED) {
        const [, name, said] = pattern.exec(line) ?? [];
        // Such as a time.
        if (name === undefined || said === undefined || IS_NUMBER.test(name)) continue;
        return { kind: "line", text: line, name: name.trim(), said: said.trim() };
      }
      return { kind: "line", text: line };
    });
}

export const NEW_SPEAKER = "new";
export const NOT_SPEAKER = "keep";
const KNOWN = "speaker:";

// What a name in the text stands for.
export type PasteChoice = typeof NEW_SPEAKER | typeof NOT_SPEAKER | `${typeof KNOWN}${string}`;

export const knownSpeaker = (id: string): PasteChoice => `${KNOWN}${id}`;
const idOf = (choice: PasteChoice) =>
  choice.startsWith(KNOWN) ? choice.slice(KNOWN.length) : null;

// The names in the text, each with what it most likely stands for.
export function guessSpeakers(pasted: readonly Pasted[], cast: Cast["speakers"]) {
  const lines = pasted.filter(({ kind }) => kind === "line");
  const named = lines.flatMap(({ name }) => name ?? []);
  // A colon may be a part of the text. It is after a name if most lines have one.
  const isDialogue = named.length * 2 >= lines.length;
  return new Map(
    [...new Set(named)].map((name): [string, PasteChoice] => {
      const same = cast.find(({ label }) => label === name);
      const close = cast.find(
        ({ label }) => label !== "" && (label.startsWith(name) || name.startsWith(label)),
      );
      const speaker = same ?? (isDialogue ? close : undefined);
      return [name, speaker ? knownSpeaker(speaker.value) : isDialogue ? NEW_SPEAKER : NOT_SPEAKER];
    }),
  );
}

export const entriesOf = (
  pasted: readonly Pasted[],
  choices: ReadonlyMap<string, PasteChoice>,
): Entry[] =>
  pasted.map(({ kind, text, name, said }) => {
    const choice = name === undefined ? NOT_SPEAKER : (choices.get(name) ?? NOT_SPEAKER);
    if (choice === NOT_SPEAKER) return { kind, text };
    const id = idOf(choice);
    return { kind, text: said!, ...(id !== null && { speaker: id }) };
  });

// What was pasted, with who speaks it, before it is put into the Script.
export function usePaste({
  pasted,
  workspace,
  uuid,
  put,
}: {
  pasted: readonly Pasted[];
  workspace: Workspace;
  uuid: () => string;
  // Takes those that were added out of `pasted`, and throws why others were not.
  put: (entries: readonly Entry[], cast: Cast | null) => Promise<void>;
}) {
  const cast = castIn(usePanel(workspace.panels, PICKER.surface, PICKER.row));
  const [chosen, setChosen] = useState<ReadonlyMap<string, PasteChoice>>(new Map());

  const guessed = cast ? guessSpeakers(pasted, cast.speakers) : new Map<string, PasteChoice>();
  const choices = new Map([...guessed].map(([name, it]) => [name, chosen.get(name) ?? it]));
  const labels = new Map(cast?.speakers.map(({ value, label }) => [value, label]));
  const speakerOf = ({ name }: Pasted) => {
    const choice = name === undefined ? NOT_SPEAKER : (choices.get(name) ?? NOT_SPEAKER);
    if (choice === NOT_SPEAKER) return undefined;
    return choice === NEW_SPEAKER ? name : labels.get(idOf(choice)!);
  };

  return {
    // The speakers of the Script. Empty if no plugin keeps any.
    speakers: cast?.speakers ?? [],
    // The names in the text, each with what it stands for.
    choices: [...choices],
    choose: (name: string, choice: PasteChoice) => setChosen(new Map(chosen).set(name, choice)),
    entries: entriesOf(pasted, choices).map((entry, at) => ({
      ...entry,
      speaker: speakerOf(pasted[at]!),
    })),
    async add() {
      const added = [...choices].flatMap(([name, choice]) =>
        choice === NEW_SPEAKER ? [{ id: speakerId(uuid()), name }] : [],
      );
      const final = new Map(choices);
      for (const { name, id } of added) final.set(name, knownSpeaker(id));
      if (cast && added.length > 0) await addSpeakers(workspace, cast.plugin, added);
      // The new speakers are there even if lines are refused, and the guess for fewer lines may be another.
      setChosen(final);
      await put(entriesOf(pasted, final), cast);
    },
  };
}

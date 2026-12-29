import type { Kind } from "@viiiv/client";

import type { Option } from "../ui/Select";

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

export const NEW = "new";
export const KEEP = "keep";
const KNOWN = "speaker:";

// What a name in the text stands for.
export type Choice = typeof NEW | typeof KEEP | `${typeof KNOWN}${string}`;

export const known = (id: string): Choice => `${KNOWN}${id}`;
export const idOf = (choice: Choice) =>
  choice.startsWith(KNOWN) ? choice.slice(KNOWN.length) : null;

// The names in the text, each with what it most likely stands for.
export function guess(pasted: readonly Pasted[], cast: readonly Option[]) {
  const lines = pasted.filter(({ kind }) => kind === "line");
  const named = lines.flatMap(({ name }) => name ?? []);
  // A colon may be a part of the text. It is after a name if most lines have one.
  const isDialogue = named.length * 2 >= lines.length;
  return new Map(
    [...new Set(named)].map((name): [string, Choice] => {
      const same = cast.find(({ label }) => label === name);
      const close = cast.find(
        ({ label }) => label !== "" && (label.startsWith(name) || name.startsWith(label)),
      );
      const speaker = same ?? (isDialogue ? close : undefined);
      return [name, speaker ? known(speaker.value) : isDialogue ? NEW : KEEP];
    }),
  );
}

export type Entry = { kind: Kind; text: string; speaker?: string };

export const entriesOf = (
  pasted: readonly Pasted[],
  choices: ReadonlyMap<string, Choice>,
): Entry[] =>
  pasted.map(({ kind, text, name, said }) => {
    const choice = name === undefined ? KEEP : (choices.get(name) ?? KEEP);
    if (choice === KEEP) return { kind, text };
    const id = idOf(choice);
    return { kind, text: said!, ...(id !== null && { speaker: id }) };
  });

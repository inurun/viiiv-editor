import { currentWords, type Text, type Words } from "@viiiv/i18n";
import { useEffect, useEffectEvent, useState } from "react";

import { isConflict } from "./edits.ts";
import type { Kind } from "./panel.ts";
import type { Workspace } from "./workspace.ts";

// The Host tells no more than these.
export const MAX_DIFFERENCES = 200;

// The whole Script in the notation that the README describes. `ver` is what a changed text is applied to.
export type ScriptText = { ver: number; text: Text };

type Side = { speaker?: Text; text: string };

export type Difference = {
  kind: Kind;
  // Where it is in the text, from 1. Missing for a row that goes.
  line?: number;
  // Missing for a new row.
  row?: number;
  before?: Side;
  after?: Side;
  isMoved: boolean;
};

// How many rows a text changes. A moved one may also be among the changed ones.
export type Plan = {
  ver: number;
  added: number;
  changed: number;
  removed: number;
  moved: number;
  differences: readonly Difference[];
};

export type LineError = { line: number; reason: Text };

// Without a plan there is at least one error.
export type TextPreview = { plan: Plan | null; errors: readonly LineError[] };

export type Change = "added" | "removed" | "changed" | "moved";

export const CHANGES: readonly Change[] = ["added", "changed", "removed", "moved"];

// A moved row may have changed too.
export function changesOf({ before, after, isMoved }: Difference): Change[] {
  if (!before) return ["added"];
  if (!after) return ["removed"];
  const isSame =
    before.text === after.text && JSON.stringify(before.speaker) === JSON.stringify(after.speaker);
  // The Host shows only the start of a long text, which may be the same.
  return [
    ...(isMoved ? ["moved" as const] : []),
    ...(isSame && isMoved ? [] : ["changed" as const]),
  ];
}

// How a person sees what a row was and what it will be. One that only moves is shown once.
export function sidesOf(t: Words, difference: Difference) {
  const show = ({ speaker, text }: Side) => {
    const said = text === "" ? t.empty : text;
    if (difference.kind === "section") return `# ${said}`;
    return speaker === undefined ? said : `${t.say(speaker)}: ${said}`;
  };
  const { before, after } = difference;
  const isKept = after && !changesOf(difference).includes("changed");
  return {
    before: before && !isKept ? show(before) : null,
    after: after ? show(after) : null,
  };
}

// A text of the whole Script that a person changes, looks through and applies all at once.
export function useScriptText(
  workspace: Pick<Workspace, "scriptText" | "previewText" | "applyText">,
  {
    run,
    error,
    isPending,
    close,
  }: {
    run: (action: () => Promise<unknown>) => void;
    error: unknown;
    isPending: boolean;
    close: () => void;
  },
) {
  const [opened, setOpened] = useState<{ ver: number; text: string } | null>(null);
  const [text, setText] = useState("");
  const [checked, setChecked] = useState<{ text: string; preview: TextPreview } | null>(null);

  const load = useEffectEvent(() =>
    run(async () => {
      const found = await workspace.scriptText();
      const own = currentWords().say(found.text);
      setOpened({ ver: found.ver, text: own });
      setText(own);
    }),
  );
  useEffect(() => load(), []);

  const check = async (ver: number) =>
    setChecked({ text, preview: await workspace.previewText(text, ver) });

  // Nothing is told about a text that has changed since.
  const preview = checked?.text === text ? checked.preview : null;
  const plan = preview?.plan ?? null;
  const count = plan ? CHANGES.reduce((sum, change) => sum + plan[change], 0) : 0;

  return {
    // Null until it is there.
    text: opened && text,
    // As it was at first, for a field that keeps what is typed by itself.
    original: opened?.text ?? null,
    setText,
    isChanged: opened !== null && text !== opened.text,
    plan,
    errors: preview?.errors ?? [],
    // What is on that line of the text.
    lineAt: (line: number) => text.split(/\r\n|\r|\n/, line)[line - 1] ?? "",
    canCheck: opened !== null && preview === null && !isPending,
    canApply: count > 0 && !isPending,
    // Somebody has changed the Script since the text was made.
    isBehind: isConflict(error) && !isPending,
    check: () => opened && run(() => check(opened.ver)),
    // What others did meanwhile shows up among the differences, so nobody takes it back unseen.
    catchUp: () =>
      opened &&
      run(async () => {
        const { ver } = await workspace.scriptText();
        setOpened({ ...opened, ver });
        await check(ver);
      }),
    apply: () =>
      opened &&
      run(async () => {
        try {
          await workspace.applyText(text, opened.ver);
        } catch (reason) {
          setChecked(null);
          throw reason;
        }
        close();
      }),
  };
}

export type ScriptTextEditing = ReturnType<typeof useScriptText>;

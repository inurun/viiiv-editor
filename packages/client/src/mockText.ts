import type { Text } from "@viiiv/i18n";

import type { Kind } from "./panel.ts";
import {
  MAX_DIFFERENCES,
  type Difference,
  type LineError,
  type Plan,
  type TextPreview,
} from "./scriptText.ts";

// What the Host does with a text of a Script, for those that stand in for it.
// It compares rows less well: a row that was moved and changed is a new one.

type Item = { kind: Kind; text: string; speaker?: string | undefined };
type Speaker = { id: string; name: Text };

const namesOf = (name: Text) => (typeof name === "string" ? [name] : Object.values(name));

export const mockRender = (
  rows: readonly Item[],
  cast: readonly Speaker[],
  say: (name: Text) => string,
) =>
  rows
    .map(({ kind, text, speaker }, at) => {
      const name = cast.find(({ id }) => id === speaker)?.name;
      const label = speaker === undefined ? "" : name === undefined ? `@${speaker}` : say(name);
      const isBare = !/^(#|\||\s*$)|^[^\n]*[:：]/.test(text);
      const mark =
        kind === "section" ? (at > 0 ? "\n# " : "# ") : label === "" && isBare ? "" : `${label}: `;
      return mark + text.replaceAll("\n", "\n| ");
    })
    .join("\n");

function parse(text: string, cast: readonly Speaker[]) {
  const items: (Item & { line: number })[] = [];
  const errors: LineError[] = [];
  let isOpen = false;
  text.split(/\r\n|\r|\n/).forEach((content, at) => {
    const line = at + 1;
    const wasOpen = isOpen;
    isOpen = content.trim() !== "";
    if (!isOpen) return;
    const [, mark, rest = ""] = /^([#|])[ \u3000\t]?(.*)$/.exec(content) ?? [];
    if (mark === "|") {
      const last = items.at(-1);
      if (last && wasOpen) last.text += `\n${rest}`;
      else {
        const [en, ja] = ["there is no row to continue", "続ける行がありません"];
        errors.push({ line, reason: { en, ja } });
      }
      return;
    }
    if (mark === "#") {
      items.push({ line, kind: "section", text: rest });
      return;
    }
    const [, label, said] = /^([^:：]*)[:：][ \u3000\t]?(.*)$/.exec(content) ?? [];
    if (label === undefined || said === undefined) {
      items.push({ line, kind: "line", text: content });
      return;
    }
    const name = label.trim();
    const speaker = cast.find((it) => `@${it.id}` === name || namesOf(it.name).includes(name));
    if (name !== "" && !speaker) {
      const [en, ja] = [`no speaker is called ${name}`, `「${name}」という話者はいません`];
      errors.push({ line, reason: { en, ja } });
      return;
    }
    items.push({ line, kind: "line", text: said, speaker: speaker?.id });
  });
  return { items, errors };
}

const isSame = (a: Item, b: Item) =>
  a.kind === b.kind && a.text === b.text && a.speaker === b.speaker;

// `rows` are what the text says, each with the row that it was.
export function mockRewrite<Row extends Item & { id: number }>(
  old: readonly Row[],
  cast: readonly Speaker[],
  text: string,
  ver: number,
): TextPreview & { rows: readonly { item: Item; from: Row | null }[] } {
  const { items, errors } = parse(text, cast);
  if (errors.length > 0) return { plan: null, errors, rows: [] };
  const places = new Map<string, number[]>();
  const keyOf = ({ kind, text: said, speaker }: Item) => JSON.stringify([kind, said, speaker]);
  old.forEach((row, at) => {
    const key = keyOf(row);
    const known = places.get(key);
    if (known) known.push(at);
    else places.set(key, [at]);
  });
  const found = items.map((item) => places.get(keyOf(item))?.shift());
  const taken = new Set(found);
  // What stands where a row was is that row with a change.
  let next = 0;
  items.forEach((item, at) => {
    const same = found[at];
    if (same === undefined && !taken.has(next) && old[next]?.kind === item.kind) {
      found[at] = next;
      taken.add(next);
    }
    if (found[at] !== undefined) next = found[at] + 1;
  });

  const sideOf = ({ text: said, speaker }: Item) => {
    const name = cast.find(({ id }) => id === speaker)?.name ?? speaker;
    return { text: said, ...(name !== undefined && { speaker: name }) };
  };
  const removed = old.filter((_, at) => !taken.has(at));
  const plan = { ver, added: 0, changed: 0, removed: removed.length, moved: 0 };
  let furthest = -1;
  const differences = items.flatMap((item, at): Difference[] => {
    const { kind, line } = item;
    const place = found[at];
    const after = sideOf(item);
    if (place === undefined) {
      plan.added++;
      return [{ kind, line, after, isMoved: false }];
    }
    const row = old[place]!;
    const isMoved = place < furthest;
    furthest = Math.max(furthest, place);
    const isChanged = !isSame(row, item);
    plan.moved += Number(isMoved);
    plan.changed += Number(isChanged);
    if (!isMoved && !isChanged) return [];
    return [{ kind, line, row: row.id, before: sideOf(row), after, isMoved }];
  });
  const gone = removed.map((row): Difference => {
    const { kind, id } = row;
    return { kind, row: id, before: sideOf(row), isMoved: false };
  });
  const all = { ...plan, differences: [...differences, ...gone].slice(0, MAX_DIFFERENCES) };
  return {
    plan: all satisfies Plan,
    errors,
    rows: items.map((item, at) => ({ item, from: old[found[at] ?? -1] ?? null })),
  };
}

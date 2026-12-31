import type { Row } from "./panel.ts";
import type { Rows } from "./rows.ts";
import type { Match } from "./workspace.ts";

// The loaded rows from `first` on, and before and after them the sections of the whole Script.
export function outlineAround(
  rows: Pick<Rows<Row>, "view" | "get">,
  sections: readonly Match[],
  { first, count }: { first: number; count: number },
) {
  const { ids, start, total } = rows.view();
  const from = start + first;
  const nearby = ids.slice(first, first + count).map((id, offset) => ({
    index: from + offset,
    id,
    text: rows.get(id)?.text ?? "",
    isSection: rows.get(id)?.kind === "section",
  }));
  const to = from + nearby.length;
  const marked = sections.map((section) => ({ ...section, isSection: true }));
  return {
    above: from,
    below: total - to,
    entries: [
      ...marked.filter(({ index }) => index < from),
      ...nearby,
      ...marked.filter(({ index }) => index >= to),
    ],
  };
}

import { useQuery } from "@tanstack/react-query";
import { FileTextIcon } from "@phosphor-icons/react/dist/csr/FileText";
import { PlusIcon } from "@phosphor-icons/react/dist/csr/Plus";
import type { Workspace } from "@viiiv/client";
import { useState } from "react";

import { formatDay } from "../day";
import type { ScriptView } from "../ipc";
import { useStarts, type Start } from "../shell/NewScript";
import { Button } from "../ui/Button";
import { EmptyState, ErrorText } from "../ui/Notice";

type Order = "name" | "edited";

const ORDERS: Record<Order, (a: ScriptView, b: ScriptView) => number> = {
  name: (a, b) => a.id.localeCompare(b.id),
  edited: (a, b) => (b.editedMs ?? 0) - (a.editedMs ?? 0),
};

function formatLength(ms: number) {
  const seconds = Math.round(ms / 1_000);
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;
}

const nameOnly = (id: string): ScriptView => ({
  id,
  preview: "",
  lines: 0,
  lengthMs: 0,
  editedMs: null,
  found: null,
});

export function ScriptsScreen({
  project,
  scripts,
  query,
  workspace,
  describe,
  open,
  create,
}: {
  project: string;
  scripts: readonly string[];
  query: string;
  workspace: Workspace | null;
  // Missing if the Host tells only the names.
  describe: ((query: string) => Promise<ScriptView[]>) | undefined;
  open: (script: string) => void;
  create: ((start: Start) => void) | undefined;
}) {
  const starts = useStarts(workspace);
  const [order, setOrder] = useState<Order>("edited");
  const { data, error } = useQuery({
    queryKey: ["scripts", project, scripts, query],
    queryFn: () => describe?.(query) ?? null,
    // The Scripts change while this is not on the screen.
    gcTime: 0,
    placeholderData: (previous) => previous,
  });
  const views = data ?? scripts.map(nameOnly);
  const wanted = query.trim().toLowerCase();
  const found = views.filter(
    ({ id, found: text }) => text !== null || id.toLowerCase().includes(wanted),
  );
  found.sort(ORDERS[order]);
  const sortable = (by: Order, label: string) => (
    <th aria-sort={order === by ? (by === "name" ? "ascending" : "descending") : "none"}>
      <Button look="quiet" onClick={() => setOrder(by)}>
        {label}
        {order === by && (by === "name" ? " ↑" : " ↓")}
      </Button>
    </th>
  );
  return (
    <>
      {create && query === "" && (
        <section aria-label="New script">
          <h2>New script</h2>
          <div className="starts">
            {starts.map(({ template, label }) => (
              <Button key={template ?? ""} onClick={() => create({ template })}>
                {template === null ? <PlusIcon /> : <FileTextIcon />}
                {label}
              </Button>
            ))}
          </div>
        </section>
      )}
      <ErrorText error={error} />
      {found.length === 0 ? (
        <EmptyState title={scripts.length === 0 ? "No scripts yet" : "Nothing found"} />
      ) : (
        <table aria-label="Scripts" className="table">
          <thead>
            <tr>
              {sortable("name", "Name")}
              {describe && <th>Length</th>}
              {describe && sortable("edited", "Edited")}
            </tr>
          </thead>
          <tbody>
            {found.map(({ id, preview, lengthMs, editedMs, found: text }) => (
              <tr key={id}>
                <td>
                  <Button aria-label={id} className="grow" look="quiet" onClick={() => open(id)}>
                    <strong>{id}</strong>
                    <span className="note">
                      {text === null ? preview : <Found query={wanted} text={text} />}
                    </span>
                  </Button>
                </td>
                {describe && (
                  <td className="time note">{lengthMs > 0 ? formatLength(lengthMs) : "–"}</td>
                )}
                {describe && (
                  <td className="note">{editedMs === null ? "–" : formatDay(editedMs)}</td>
                )}
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </>
  );
}

function Found({ text, query }: { text: string; query: string }) {
  const at = text.toLowerCase().indexOf(query);
  if (at < 0 || query === "") return text;
  // Far into a long line, the match would not be seen.
  const from = at > 24 ? at - 16 : 0;
  return (
    <>
      {from > 0 && "…"}
      {text.slice(from, at)}
      <mark>{text.slice(at, at + query.length)}</mark>
      {text.slice(at + query.length)}
    </>
  );
}

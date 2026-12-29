import { useQuery } from "@tanstack/react-query";
import { DotsThreeIcon } from "@phosphor-icons/react/dist/csr/DotsThree";
import { FileTextIcon } from "@phosphor-icons/react/dist/csr/FileText";
import { PlusIcon } from "@phosphor-icons/react/dist/csr/Plus";
import type { Workspace } from "@viiiv/client";
import { useEffect, useState } from "react";

import { useAction } from "../action";
import { formatDay } from "../day";
import type { ScriptView } from "../ipc";
import type { Model } from "../shell/model";
import { NameForm } from "../shell/NameForm";
import { useStarts, type Start } from "../shell/NewScript";
import { Button, IconButton } from "../ui/Button";
import { ConfirmDialog, Dialog } from "../ui/Dialog";
import { Initial } from "../ui/Initial";
import { Menu } from "../ui/Menu";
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
  speakers: [],
  found: null,
});

const MAX_SPEAKERS = 4;

// The Host reads every Script for each query.
const TYPING_MS = 250;

function useSettled(query: string) {
  const [settled, setSettled] = useState(query);
  useEffect(() => {
    const timer = setTimeout(() => setSettled(query), TYPING_MS);
    return () => clearTimeout(timer);
  }, [query]);
  // Nothing to search for needs no wait.
  return query === "" ? "" : settled;
}

export function ScriptsScreen({
  project,
  scripts,
  query,
  workspace,
  describe,
  manage,
  open,
  create,
}: {
  project: string;
  scripts: readonly string[];
  query: string;
  workspace: Workspace | null;
  // Missing if the Host tells only the names.
  describe: ((query: string) => Promise<ScriptView[]>) | undefined;
  manage: Model["manageScripts"];
  open: (script: string) => void;
  create: ((start: Start) => void) | undefined;
}) {
  const starts = useStarts(workspace);
  const [order, setOrder] = useState<Order>("edited");
  const [renaming, setRenaming] = useState<string | null>(null);
  const [removing, setRemoving] = useState<string | null>(null);
  const removal = useAction();
  const asked = useSettled(query);
  const { data, error } = useQuery({
    queryKey: ["scripts", project, scripts, asked],
    queryFn: async () => (describe ? { views: await describe(asked), query: asked } : null),
    // The Scripts change while this is not on the screen.
    gcTime: 0,
    placeholderData: (previous) => previous,
  });
  // What is shown always belongs to one query, also while a person types the next one.
  const { views, query: answered } = data ?? { views: scripts.map(nameOnly), query };
  const wanted = answered.trim().toLowerCase();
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
      <ErrorText error={error ?? removal.error} />
      {found.length === 0 ? (
        <EmptyState title={scripts.length === 0 ? "No scripts yet" : "Nothing found"} />
      ) : (
        <table aria-label="Scripts" className="table">
          <thead>
            <tr>
              {sortable("name", "Name")}
              {describe && <th>Speakers</th>}
              {describe && <th>Length</th>}
              {describe && sortable("edited", "Edited")}
              {manage && <th aria-label="Actions" />}
            </tr>
          </thead>
          <tbody>
            {found.map(({ id, preview, lengthMs, editedMs, speakers, found: text }) => (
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
                  <td>
                    <span className="cast">
                      {speakers.length === 0 && <span className="note">–</span>}
                      {speakers.slice(0, MAX_SPEAKERS).map((name, at) => (
                        // Two may have the same name.
                        // oxlint-disable-next-line react/no-array-index-key
                        <Initial key={at} name={name} />
                      ))}
                      {speakers.length > MAX_SPEAKERS && (
                        <span className="note" title={speakers.slice(MAX_SPEAKERS).join(", ")}>
                          +{speakers.length - MAX_SPEAKERS}
                        </span>
                      )}
                    </span>
                  </td>
                )}
                {describe && (
                  <td className="time note">{lengthMs > 0 ? formatLength(lengthMs) : "–"}</td>
                )}
                {describe && (
                  <td className="note">{editedMs === null ? "–" : formatDay(editedMs)}</td>
                )}
                {manage && (
                  <td className="more">
                    <Menu
                      items={[
                        { label: "Rename…", run: () => setRenaming(id) },
                        { label: "Delete…", run: () => setRemoving(id) },
                      ]}
                      trigger={
                        <IconButton label={`More about ${id}`}>
                          <DotsThreeIcon />
                        </IconButton>
                      }
                    />
                  </td>
                )}
              </tr>
            ))}
          </tbody>
        </table>
      )}
      {manage && (
        <>
          <Dialog
            isOpen={renaming !== null}
            onOpenChange={(isOpen) => !isOpen && setRenaming(null)}
            title="Rename script"
          >
            {renaming !== null && (
              <NameForm
                create={async (name) => {
                  if (name !== renaming) await manage.rename(renaming, name);
                  setRenaming(null);
                }}
                initial={renaming}
                label="Name"
                submit="Rename"
              />
            )}
          </Dialog>
          <ConfirmDialog
            isOpen={removing !== null}
            label="Delete"
            note="Its lines and what Plugins saved in it are deleted for everyone. This can’t be undone."
            onOpenChange={(isOpen) => !isOpen && setRemoving(null)}
            run={() => removing !== null && removal.mutate(() => manage.remove(removing))}
            title={`Delete “${removing ?? ""}”?`}
          />
        </>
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

import type { ScriptKey } from "@viiiv/client";

import { subjectOfProject } from "./devProjects";
import type { JoinedHost, Subject } from "./ipc";
import { both } from "./devText";

const KEY = "joined";

// A page that this one opens gets a copy of it.
const load = () => JSON.parse(sessionStorage.getItem(KEY) ?? "[]") as JoinedHost[];
const save = (hosts: JoinedHost[]) => sessionStorage.setItem(KEY, JSON.stringify(hosts));
const without = (id: string) => load().filter((host) => host.id !== id);
const show = (id: string) => void globalThis.open(`?joined=${encodeURIComponent(id)}`);

const here = () => new URLSearchParams(globalThis.location?.search).get("joined");
const update = (change: (host: JoinedHost) => JoinedHost) =>
  save(load().map((host) => (host.id === here() ? change(host) : host)));

type Args = { id: string; host: JoinedHost; secret: string; last: ScriptKey };

const commands: Record<string, (args: Args) => unknown> = {
  subject(): Subject {
    const id = here();
    if (id === null) return subjectOfProject();
    const host = load().find((found) => found.id === id);
    if (!host) throw both("this PC does not know that Host", "この PC はそのホストを知りません");
    return { type: "joined", host };
  },
  joined_hosts: () => load().map(({ id, name }) => ({ id, name })),
  join_host({ host }) {
    save([...without(host.id), host]);
    show(host.id);
  },
  joined_paired: ({ secret }) =>
    update((host) =>
      host.pairing.secret === secret
        ? { ...host, pairing: { ...host.pairing, secret: null } }
        : host,
    ),
  joined_opened: ({ last }) => update((host) => ({ ...host, last })),
  open_joined: ({ id }) => show(id),
  forget_joined: ({ id }) => save(without(id)),
};

// Keeps the Hosts of other PCs as the app does. The connection to them is a real one.
export function runJoined(command: string, args: Record<string, unknown> | undefined) {
  const run = commands[command];
  return run && Promise.resolve(run(args as Args)).then((result) => result ?? null);
}

import {
  createValue,
  type Account,
  type Assets,
  type PluginShortcuts,
  type Role,
  type ScriptKey,
  type ScriptView,
  type Speaker,
  type Store,
  type Workspace,
} from "@viiiv/client";
import { everywhere, type Text } from "@viiiv/i18n";
import type { Slots } from "@viiiv/ui-tree";

import { createArtifacts } from "./artifacts.ts";
import { toBase64Url } from "./bytes.ts";
import { encode, MAX_REQUEST_BYTES, type Received } from "./channel.ts";
import { createLink, type LinkState } from "./link.ts";
import { createManager } from "./manager.ts";
import type { Pairing, Random } from "./pairing.ts";
import {
  createScript,
  createShows,
  type Ask,
  type CurrentMessage,
  type Found,
  type NotesMessage,
  type PanelMessage,
  type PeopleMessage,
  type ReplyMessage,
  type RowsMessage,
  type Script,
  type Shows,
  type VoicesMessage,
} from "./script.ts";
import { createWaiting } from "./waiting.ts";

export type SharedProject = {
  id: string;
  name: Text;
  canCreateScripts: boolean;
  // Whether this person may rename and delete there, and see the files of the Project.
  canOrganize: boolean;
  // Its folder is not where it was.
  isMissing: boolean;
  scripts: string[];
};

// All that this device may see and do there.
export type Access = { role: Role; canCreateProjects: boolean; projects: SharedProject[] };

type Message =
  | RowsMessage
  | PanelMessage
  | NotesMessage
  | CurrentMessage
  | VoicesMessage
  | PeopleMessage
  | ReplyMessage
  | ({ type: "access" } & Access)
  | { type: "closed"; at: ScriptKey; shows: number; reason: Text }
  | { type: "created"; id: number; at: ScriptKey | null; error: Text | null }
  | ({ type: "found"; id: number; error: Text | null } & Found)
  | { type: "answer"; id: number; answer: unknown; error: Text | null }
  | { type: "artifactFailed"; id: number; error: Text }
  | { type: "store"; store: Store }
  | { type: "account"; account: Account }
  | { type: "shortcuts"; plugins: PluginShortcuts[] }
  | { type: "managed"; id: number; error: Text | null; page?: string };

export type RemoteHost = ReturnType<typeof connectHost>;

const TOO_LARGE = everywhere((t) => t.remote.tooLarge);
const LOST = everywhere((t) => t.remote.connectionLostUnknown);
const isSameScript = (a: ScriptKey, b: ScriptKey) =>
  a.projectId === b.projectId && a.scriptId === b.scriptId;

// Keeps this device connected to the Host, where it chooses a Script by itself.
export function connectHost({
  pairing,
  name,
  random,
  onPaired,
  last = null,
  onOpened = () => {},
  hasKeys = false,
  speaker,
  open,
  wrapSlots,
  measure,
}: {
  pairing: Pairing;
  name: string;
  random: Random;
  onPaired: (pairing: Pairing) => void;
  // The Script that this device had open before. Otherwise it is the first one that the Host shares.
  last?: ScriptKey | null;
  onOpened?: (at: ScriptKey) => void;
  // Asks for the shortcuts of plugins, which a phone has no use for.
  hasKeys?: boolean;
  // How this device plays a Script.
  speaker: Speaker;
  open?: (url: string) => WebSocket;
  wrapSlots?: (slots: Slots) => Slots;
  measure?: <T>(action: string, run: () => Promise<T>) => Promise<T>;
}) {
  const state = createValue<LinkState>("connecting");
  const access = createValue<Access | null>(null);
  const workspace = createValue<Workspace | null>(null);
  const notice = createValue<Text>("");
  const store = createValue<Store | null>(null);
  const account = createValue<Account | null>(null);
  const shortcuts = createValue<readonly PluginShortcuts[] | null>(null);
  let script: Script | null = null;
  // Scripts that were left, for as long as the Host has not answered all that was done there.
  let left: Script[] = [];
  let shows: Shows = createShows();
  // The Host forgets it with the connection or with the role.
  let isStoreWatched = false;

  const send = (message: unknown) => link.send(message);
  const isOnline = () => state.get() === "online";
  const artifacts = createArtifacts(send);
  const management = createManager(send, isOnline);
  const creations = createWaiting<ScriptKey>(isOnline);
  const searches = createWaiting<Found>(isOnline);
  const questions = createWaiting<unknown>(isOnline);
  const ask = (async (about) => {
    // It would end the connection.
    if (encode({ about }).length > MAX_REQUEST_BYTES) throw TOO_LARGE;
    return questions.ask((id) => send({ type: "ask", id, about }));
  }) as Ask;

  function leave() {
    script?.leave();
    if (script) left.push(script);
    script = null;
  }

  function openScript(at: ScriptKey) {
    if (script && isSameScript(script.workspace.at, at)) return;
    // The last one stays, because its screen commits what was typed there only while it goes away.
    left = left.filter((other) => !other.isSettled());
    leave();
    notice.set("");
    script = createScript({
      at,
      client: toBase64Url(random(16)),
      send,
      artifact: artifacts.load,
      search: (where, query) => searches.ask((id) => send({ type: "find", id, at: where, query })),
      ask,
      speaker,
      ...(wrapSlots && { wrapSlots }),
      ...(measure && { measure }),
      shows: () => shows,
    });
    script.open();
    workspace.set(script.workspace);
  }

  function confirmOpened(at: ScriptKey) {
    if (last && isSameScript(last, at)) return;
    last = at;
    onOpened(at);
  }

  function receiveAccess({ role, canCreateProjects, projects }: Access) {
    access.set({ role, canCreateProjects, projects });
    if (role === "owner") {
      if (!isStoreWatched) send({ type: "watchStore" });
      isStoreWatched = true;
    } else {
      isStoreWatched = false;
      store.set(null);
      account.set(null);
    }
    const shared = projects.find(({ scripts }) => scripts.length > 0);
    // Nobody is taken to another Script because the one before was closed.
    if (!script && notice.get() === "" && shared) {
      openScript({ projectId: shared.id, scriptId: shared.scripts[0]! });
    }
  }

  function receiveReply(message: ReplyMessage) {
    if (script?.client === message.client) {
      script.receiveReply(message);
      return;
    }
    const other = left.find(({ client }) => client === message.client);
    if (!other) return;
    other.receiveReply(message);
    if (message.error !== null) {
      const { error } = message;
      const { scriptId } = other.workspace.at;
      notice.set(everywhere((t) => t.remote.notSaved(scriptId, t.say(error))));
    }
  }

  function receive(received: Received) {
    if ("bytes" in received) {
      artifacts.receive(received.bytes);
      return;
    }
    const message = received.json as Message;
    const isHere = "at" in message && message.at !== null && script !== null;
    const current = isHere && isSameScript(script!.workspace.at, message.at!) ? script : null;
    switch (message.type) {
      case "access":
        receiveAccess(message);
        return;
      case "rows":
        if (current?.receiveRows(message)) confirmOpened(message.at);
        return;
      case "panel":
        current?.receivePanel(message);
        return;
      case "notes":
        current?.receiveNotes(message);
        return;
      case "current":
        current?.receiveCurrent(message);
        return;
      case "voices":
        current?.receiveVoices(message);
        return;
      case "people":
        current?.receivePeople(message);
        return;
      case "closed":
        // A later Show may already have asked for something else.
        if (!current?.isAnsweredBy(message.shows)) return;
        shows.answer(message.shows);
        leave();
        workspace.set(null);
        notice.set(everywhere((t) => t.remote.closed(message.at.scriptId, t.say(message.reason))));
        return;
      case "created":
        creations.settle(message.id, message.at ?? undefined, message.error);
        return;
      case "reply":
        receiveReply(message);
        return;
      case "found":
        searches.settle(message.id, message, message.error);
        return;
      case "answer":
        questions.settle(message.id, message.answer, message.error);
        return;
      case "artifactFailed":
        artifacts.fail(message.id, message.error);
        return;
      case "store":
        store.set(message.store);
        return;
      case "account":
        account.set(message.account);
        return;
      case "shortcuts":
        shortcuts.set(message.plugins);
        return;
      case "managed":
        management.receive(message.id, message.error, message.page);
    }
  }

  const link = createLink({
    pairing,
    name,
    random,
    ...(open && { open }),
    events: {
      onPaired,
      onMessage: receive,
      onOpen() {
        shows = createShows();
        isStoreWatched = false;
        if (hasKeys) send({ type: "watchShortcuts" });
        // Waiting for the access first would cost another round trip.
        if (script) script.open();
        else if (last && notice.get() === "") openScript(last);
        for (const other of [...left, ...(script ? [script] : [])]) other.repeat();
      },
      onState(next) {
        if (next !== "online") {
          artifacts.failAll(everywhere((t) => t.remote.connectionLost));
          management.failAll(LOST);
          creations.failAll(LOST);
          searches.failAll(everywhere((t) => t.remote.connectionLost));
          questions.failAll(LOST);
        }
        if (next === "refused") {
          access.set(null);
          store.set(null);
          account.set(null);
          shortcuts.set(null);
        }
        state.set(next);
      },
    },
  });

  type Creation =
    | { type: "createScript"; project: string; script: string }
    | { type: "createProject"; name: string };

  async function create(message: Creation) {
    const at = await creations.ask((id) => send({ ...message, id }));
    openScript(at);
  }

  return {
    state,
    // Null until the Host has told about it.
    access,
    // Null while no Script is open on this device.
    workspace,
    // Why a Script was closed or did not take an action after it was left. Empty if nothing happened.
    notice,
    open: openScript,
    // Both open what they have made.
    createScript: (project: string, label: string) =>
      create({ type: "createScript", project, script: label }),
    createProject: (label: string) => create({ type: "createProject", name: label }),
    // What the Scripts that are shared are about, where `query` is looked for too.
    describeScripts: (project: string, query: string) =>
      ask<ScriptView[]>({ type: "scripts", project, query }),
    // The one that is open stays open under its new name.
    async renameScript(at: ScriptKey, to: string) {
      const wasOpen = last !== null && isSameScript(last, at);
      const renamed = await ask<ScriptKey>({ type: "renameScript", at, to });
      if (wasOpen) openScript(renamed);
    },
    deleteScript: (at: ScriptKey) => ask<null>({ type: "deleteScript", at }),
    renameProject: (project: string, label: string) =>
      ask<null>({ type: "renameProject", project, name: label }),
    assets: (project: string) => ask<Assets>({ type: "assets", project }),
    asset: artifacts.loadAsset,
    // Both are null for a guest, and until the Host has told about them.
    store,
    account,
    // Those that this person may run. Null until the Host has told about them.
    shortcuts,
    manager: management.manager,
    accountManager: management.accountManager,
    wake: link.wake,
    stop() {
      const ended = everywhere((t) => t.remote.connectionEnded);
      link.stop();
      management.failAll(ended);
      creations.failAll(ended);
      searches.failAll(ended);
      questions.failAll(ended);
      artifacts.failAll(ended);
      for (const other of [...left, ...(script ? [script] : [])]) other.close(ended);
    },
  };
}

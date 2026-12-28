import { createValue, type Account, type Store } from "@viiiv/client";
import type { Slots } from "@viiiv/ui-tree";

import { createArtifacts } from "./artifacts.ts";
import { toBase64Url } from "./bytes.ts";
import type { Received } from "./channel.ts";
import { createLink, type LinkState } from "./link.ts";
import { createManager } from "./manager.ts";
import type { Pairing, Random } from "./pairing.ts";
import {
  createScript,
  createShows,
  FIRST_SHOW,
  type PanelMessage,
  type ReplyMessage,
  type RowsMessage,
  type Script,
  type Shows,
} from "./script.ts";
import type { Workspace } from "./workspace.ts";

type Message =
  | RowsMessage
  | PanelMessage
  | ReplyMessage
  | { type: "artifactFailed"; id: number; error: string }
  | { type: "store"; store: Store }
  | { type: "account"; account: Account }
  | { type: "managed"; id: number; error: string | null };

export type RemoteHost = ReturnType<typeof connectHost>;

// Keeps this device connected to the Host and follows the Script that is open there.
export function connectHost({
  pairing,
  name,
  random,
  onPaired,
  open,
  wrapSlots,
  measure,
}: {
  pairing: Pairing;
  name: string;
  random: Random;
  onPaired: (pairing: Pairing) => void;
  open?: (url: string) => WebSocket;
  wrapSlots?: (slots: Slots) => Slots;
  measure?: (action: string, run: () => Promise<void>) => Promise<void>;
}) {
  const state = createValue<LinkState>("connecting");
  const workspace = createValue<Workspace | null>(null);
  const store = createValue<Store | null>(null);
  const account = createValue<Account | null>(null);
  let script: Script | null = null;
  let shows: Shows = createShows();

  const artifacts = createArtifacts((message) => link.send(message));

  const management = createManager(
    (message) => link.send(message),
    () => state.get() === "online",
  );

  function openScript(id: string) {
    return createScript({
      id,
      client: toBase64Url(random(16)),
      send: (message) => link.send(message),
      artifact: artifacts.load,
      ...(wrapSlots && { wrapSlots }),
      ...(measure && { measure }),
      shows: () => shows,
    });
  }

  function receiveRows(message: RowsMessage) {
    if (message.script === script?.id) {
      script.receiveRows(message);
      return;
    }
    const previous = script;
    previous?.close("別の Script が開かれました");
    script = message.script === null ? null : openScript(message.script);
    script?.receiveRows(message);
    // The Host still shows the place in the Script before.
    if (previous) script?.show();
    workspace.set(script?.workspace ?? null);
  }

  function receive(received: Received) {
    if ("bytes" in received) {
      artifacts.receive(received.bytes);
      return;
    }
    const message = received.json as Message;
    switch (message.type) {
      case "rows":
        receiveRows(message);
        return;
      case "panel":
        if (message.script === script?.id) script.receivePanel(message);
        return;
      case "reply":
        script?.receiveReply(message);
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
      case "managed":
        management.receive(message.id, message.error);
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
        if (script) script.resume();
        else {
          shows.add(null);
          link.send(FIRST_SHOW);
        }
        link.send({ type: "watchStore" });
      },
      onState(next) {
        if (next !== "online") {
          artifacts.failAll("接続が切れました");
          management.failAll("接続が切れました。結果は一覧で確かめてください");
        }
        state.set(next);
      },
    },
  });

  return {
    state,
    // Null while no Script is open on the Host.
    workspace,
    // Null until the Host has told about it.
    store,
    // Null until the Host has told about it, which an older one never does.
    account,
    manager: management.manager,
    accountManager: management.accountManager,
    wake: link.wake,
    stop() {
      link.stop();
      management.failAll("接続を終了しました");
      script?.close("接続を終了しました");
    },
  };
}

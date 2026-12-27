import { createValue } from "@viiiv/client";
import type { Slots } from "@viiiv/ui-tree";

import { createArtifacts } from "./artifacts.ts";
import { toBase64Url } from "./bytes.ts";
import type { Received } from "./channel.ts";
import { createLink, type LinkState } from "./link.ts";
import type { Pairing, Random } from "./pairing.ts";
import {
  createScript,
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
  | { type: "artifactFailed"; id: number; error: string };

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
  let script: Script | null = null;
  let shows: Shows = { sent: 0, answered: 0 };

  const artifacts = createArtifacts((message) => link.send(message));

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
        shows = { sent: 0, answered: 0 };
        if (script) script.resume();
        else {
          shows.sent++;
          link.send(FIRST_SHOW);
        }
      },
      onState(next) {
        if (next !== "online") artifacts.failAll("接続が切れました");
        state.set(next);
      },
    },
  });

  return {
    state,
    // Null while no Script is open on the Host.
    workspace,
    wake: link.wake,
    stop() {
      link.stop();
      script?.close("接続を終了しました");
    },
  };
}

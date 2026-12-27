import { greet, type Channel, type Received } from "./channel.ts";
import type { Pairing, Random } from "./pairing.ts";

const PING_INTERVAL_MS = 20_000;
// The Relay answers every ping, so a longer silence means that the connection is gone.
const SILENCE_LIMIT_MS = 45_000;
const CONNECT_LIMIT_MS = 10_000;
const PROBE_LIMIT_MS = 2_000;
const MIN_RETRY_MS = 250;
const MAX_RETRY_MS = 10_000;
const REFUSED = 4403;
// The Relay says so before it closes the socket, because that may be reported much later.
const CLOSING = /^close (\d+)$/;

export type LinkState = "connecting" | "online" | "refused";

export type LinkEvents = {
  // The Host has let this device in. Nothing sent before has arrived for certain.
  onOpen: () => void;
  onMessage: (message: Received) => void;
  onState: (state: LinkState) => void;
  // The Host has confirmed the pairing, so `pairing` replaces the one with the secret.
  onPaired: (pairing: Pairing) => void;
};

export function createLink({
  pairing: given,
  name,
  random,
  events,
  open = (url) => new WebSocket(url),
}: {
  pairing: Pairing;
  name: string;
  random: Random;
  events: LinkEvents;
  open?: (url: string) => WebSocket;
}) {
  let pairing = given;
  let socket: WebSocket | null = null;
  let channel: Channel | null = null;
  let isWelcome = false;
  // The Host does not take the code. It may have paired this device before the code was gone.
  let isCodeRefused = false;
  let retryMs = MIN_RETRY_MS;
  let retry: ReturnType<typeof setTimeout> | undefined;
  let limit: ReturnType<typeof setTimeout> | undefined;
  let ping: ReturnType<typeof setInterval> | undefined;

  function drop() {
    clearTimeout(retry);
    clearTimeout(limit);
    clearInterval(ping);
    socket?.close();
    socket = channel = null;
    isWelcome = false;
  }

  function reconnect() {
    drop();
    events.onState("connecting");
    retry = setTimeout(connect, retryMs);
    retryMs = Math.min(retryMs * 2, MAX_RETRY_MS);
  }

  function expect(limitMs: number) {
    clearTimeout(limit);
    limit = setTimeout(reconnect, limitMs);
  }

  function connect() {
    drop();
    events.onState("connecting");
    const handshake = greet(isCodeRefused ? { ...pairing, secret: null } : pairing, random);
    const current = open(`${pairing.relay}/client/${pairing.room}`);
    current.binaryType = "arraybuffer";
    socket = current;
    expect(CONNECT_LIMIT_MS);

    // An old socket may still report something later, which must not reach the new connection.
    const listen = <E>(type: string, listener: (event: E) => void) =>
      current.addEventListener(type, (event) => {
        if (socket === current) listener(event as E);
      });

    listen("open", () => {
      current.send(handshake.greeting);
      ping = setInterval(() => current.send("ping"), PING_INTERVAL_MS);
    });
    listen<MessageEvent>("message", ({ data }) => {
      if (isWelcome) expect(SILENCE_LIMIT_MS);
      if (typeof data === "string") {
        const [, code] = CLOSING.exec(data) ?? [];
        if (code !== undefined) close(Number(code));
        return;
      }
      try {
        receive(new Uint8Array(data as ArrayBuffer), handshake.accept);
      } catch {
        // A Host that does not know the secret of the code will not learn it later.
        if (!channel && isCodeInUse()) refuse();
        else reconnect();
      }
    });
    listen<CloseEvent>("close", ({ code }) => close(code));
  }

  function close(code: number) {
    if (code === REFUSED && !isWelcome) refuse();
    else reconnect();
  }

  const isCodeInUse = () => pairing.secret !== null && !isCodeRefused;

  function refuse() {
    if (isCodeInUse()) {
      isCodeRefused = true;
      connect();
      return;
    }
    drop();
    events.onState("refused");
  }

  function receive(frame: Uint8Array, accept: (reply: Uint8Array) => Channel) {
    if (!channel) {
      channel = accept(frame);
      send({ name });
      events.onOpen();
      return;
    }
    const message = channel.open(frame);
    if (!isWelcome) {
      isWelcome = true;
      retryMs = MIN_RETRY_MS;
      expect(SILENCE_LIMIT_MS);
      if (pairing.secret !== null) {
        pairing = { ...pairing, secret: null };
        events.onPaired(pairing);
      }
      events.onState("online");
    }
    if (message) events.onMessage(message);
  }

  function send(message: unknown) {
    if (!channel || socket?.readyState !== WebSocket.OPEN) return;
    for (const frame of channel.seal(message)) socket.send(frame);
  }

  connect();

  return {
    // Does nothing while there is no connection.
    send,
    // Finds out at once whether the connection survived, such as after the app was in the background.
    wake() {
      if (isWelcome && socket?.readyState === WebSocket.OPEN) {
        socket.send("ping");
        expect(PROBE_LIMIT_MS);
      } else if (retry !== undefined && !socket) {
        retryMs = MIN_RETRY_MS;
        connect();
      }
    },
    stop: drop,
  };
}

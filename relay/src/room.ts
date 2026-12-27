import { DurableObject } from "cloudflare:workers";

import { CLOSED, DATA, decode, encode, OPENED } from "./frame.ts";
import { Close, MAX_CLIENTS, MAX_FRAME_BYTES } from "./limits.ts";

// Clients and the Host send a ping every 20 seconds, which has to fit into the limit more than once.
export type RoomEnv = { SILENCE_LIMIT_MS: number };

type Peer = { connection: number | null; since: number };

const peerOf = (socket: WebSocket) => socket.deserializeAttachment() as Peer;
const isOpen = (socket: WebSocket) => socket.readyState === WebSocket.OPEN;

// Some clients report a closed socket only once its TCP connection ends, which can take seconds.
function close(socket: WebSocket, code: number) {
  socket.send(`close ${code}`);
  socket.close(code);
}

// Forwards sealed frames between one Host and its clients. It keeps nothing, so it can sleep at any time.
export class Room extends DurableObject<RoomEnv> {
  constructor(ctx: DurableObjectState, env: RoomEnv) {
    super(ctx, env);
    ctx.setWebSocketAutoResponse(new WebSocketRequestResponsePair("ping", "pong"));
  }

  override async fetch(request: Request) {
    const { 0: outer, 1: inner } = new WebSocketPair();
    if (new URL(request.url).pathname.startsWith("/host/")) this.#admitHost(inner);
    else this.#admitClient(inner);
    if ((await this.ctx.storage.getAlarm()) === null) await this.#watch();
    return new Response(null, { status: 101, webSocket: outer });
  }

  #admitHost(socket: WebSocket) {
    // A new Host knows nothing about the clients of the one before.
    this.#sockets("client").forEach((client) => close(client, Close.hostOffline));
    this.#sockets("host").forEach((host) => close(host, Close.replaced));
    this.#accept(socket, "host", null);
  }

  #admitClient(socket: WebSocket) {
    const host = this.#host();
    const isFull = this.#sockets("client").length >= MAX_CLIENTS;
    // The number is random, so a late frame for a closed connection cannot reach a new one.
    const connection = crypto.getRandomValues(new Uint32Array(1))[0]!;
    this.#accept(socket, "client", connection);
    // A browser or a phone cannot see why an upgrade fails, only why a socket is closed.
    if (!host) close(socket, Close.hostOffline);
    else if (isFull) close(socket, Close.tooMany);
    else host.send(encode(OPENED, connection));
  }

  #accept(socket: WebSocket, role: "host" | "client", connection: number | null) {
    this.ctx.acceptWebSocket(socket, connection === null ? [role] : [role, `${connection}`]);
    socket.serializeAttachment({ connection, since: Date.now() } satisfies Peer);
  }

  override webSocketMessage(socket: WebSocket, message: string | ArrayBuffer) {
    if (!isOpen(socket)) return;
    if (typeof message === "string") {
      close(socket, Close.unsupported);
      return;
    }
    const { connection } = peerOf(socket);
    if (connection === null) this.#fromHost(socket, message);
    else if (message.byteLength > MAX_FRAME_BYTES) this.#leave(socket, connection, Close.tooLarge);
    else this.#host()?.send(encode(DATA, connection, message));
  }

  #fromHost(host: WebSocket, message: ArrayBuffer) {
    const frame = decode(message);
    if (!frame) return;
    if (frame.payload.byteLength > MAX_FRAME_BYTES) {
      close(host, Close.tooLarge);
      return;
    }
    const [client] = this.#sockets(`${frame.connection}`);
    if (frame.type === DATA) client?.send(frame.payload);
    if (frame.type === CLOSED && client) close(client, Close.refused);
  }

  override webSocketClose(socket: WebSocket) {
    const { connection } = peerOf(socket);
    if (connection !== null) this.#host()?.send(encode(CLOSED, connection));
    else if (!this.#host()) {
      this.#sockets("client").forEach((client) => close(client, Close.hostOffline));
    }
  }

  override webSocketError(socket: WebSocket) {
    this.webSocketClose(socket);
  }

  override async alarm() {
    const now = Date.now();
    // A peer out of reach keeps its socket closing for long, and sending to that one throws.
    for (const socket of this.ctx.getWebSockets().filter(isOpen)) {
      const { connection, since } = peerOf(socket);
      const heard = this.ctx.getWebSocketAutoResponseTimestamp(socket)?.getTime() ?? since;
      if (now - heard <= this.env.SILENCE_LIMIT_MS) continue;
      if (connection === null) close(socket, Close.timeout);
      else this.#leave(socket, connection, Close.timeout);
    }
    if (this.ctx.getWebSockets().some(isOpen)) await this.#watch();
  }

  // A connection that is gone may never report that it closed, so the Host is told now.
  #leave(client: WebSocket, connection: number, code: number) {
    close(client, code);
    this.#host()?.send(encode(CLOSED, connection));
  }

  #watch() {
    return this.ctx.storage.setAlarm(Date.now() + this.env.SILENCE_LIMIT_MS);
  }

  #sockets(tag: string) {
    return this.ctx.getWebSockets(tag).filter(isOpen);
  }

  #host() {
    return this.#sockets("host")[0];
  }
}

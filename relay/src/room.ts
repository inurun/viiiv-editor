import { DurableObject, exports } from "cloudflare:workers";

import { PROTOCOL, speaksProtocol } from "./auth.ts";
import { CLOSED, DATA, decode, encode, OPENED } from "./frame.ts";
import { Close, MAX_CLIENTS, MAX_FRAME_BYTES } from "./limits.ts";
import { Meter } from "./meter.ts";

// Clients and the Host send a ping every 20 seconds, which has to fit into the limit more than once.
export type RoomEnv = { SILENCE_LIMIT_MS: number };

// Set by the Worker after it has checked the token of a Host.
export const USER_HEADER = "X-Viiiv-User";
// A lease has to survive a late alarm.
const LEASE_ALARMS = 3;

type Peer = { since: number } & (
  | { connection: number }
  | { connection: null; user: string | null }
);

const peerOf = (socket: WebSocket) => socket.deserializeAttachment() as Peer;
const isOpen = (socket: WebSocket) => socket.readyState === WebSocket.OPEN;

// Some clients report a closed socket only once its TCP connection ends, which can take seconds.
function close(socket: WebSocket, code: number) {
  socket.send(`close ${code}`);
  socket.close(code);
}

// Forwards sealed frames between one Host and its clients. It keeps nothing, so it can sleep at any time.
export class Room extends DurableObject<RoomEnv> {
  #fromHostMeter = new Meter();
  #fromClientsMeter = new Meter();

  constructor(ctx: DurableObjectState, env: RoomEnv) {
    super(ctx, env);
    ctx.setWebSocketAutoResponse(new WebSocketRequestResponsePair("ping", "pong"));
  }

  override async fetch(request: Request) {
    const { 0: outer, 1: inner } = new WebSocketPair();
    if (new URL(request.url).pathname.startsWith("/host/")) {
      const user = request.headers.get(USER_HEADER);
      if (!(await this.#hold(user, 1))) return new Response(null, { status: 429 });
      this.#admitHost(inner, user);
      // The Host before may have given its lease back meanwhile.
      this.ctx.waitUntil(this.#settle());
    } else await this.#admitClient(inner);
    // Anybody can knock at a room without a Host, so that must leave nothing behind.
    if (this.#host() && (await this.ctx.storage.getAlarm()) === null) await this.#watch();
    const headers = new Headers(
      speaksProtocol(request) ? { "Sec-WebSocket-Protocol": PROTOCOL } : [],
    );
    return new Response(null, { status: 101, webSocket: outer, headers });
  }

  #admitHost(socket: WebSocket, user: string | null) {
    const before = this.#user();
    if (before !== user) this.ctx.waitUntil(this.#hold(before, 0));
    // A new Host knows nothing about the clients of the one before.
    this.#sockets("client").forEach((client) => close(client, Close.hostOffline));
    this.#sockets("host").forEach((host) => close(host, Close.replaced));
    this.#accept(socket, ["host"], { connection: null, user, since: Date.now() });
  }

  async #admitClient(socket: WebSocket) {
    const host = this.#host();
    const isFull = this.#sockets("client").length >= MAX_CLIENTS;
    // The number is random, so a late frame for a closed connection cannot reach a new one.
    const connection = crypto.getRandomValues(new Uint32Array(1))[0]!;
    const peer = { connection, since: Date.now() };
    this.#accept(socket, ["client", `${connection}`], peer);
    // A browser or a phone cannot see why an upgrade fails, only why a socket is closed.
    if (!host) close(socket, Close.hostOffline);
    else if (isFull) close(socket, Close.tooMany);
    else if (!(await this.#settle())) close(socket, Close.tooMany);
    else if (isOpen(socket)) this.#host()?.send(encode(OPENED, connection));
  }

  #accept(socket: WebSocket, tags: string[], peer: Peer) {
    this.ctx.acceptWebSocket(socket, tags);
    socket.serializeAttachment(peer);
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
    else if (!this.#mayPass(this.#fromClientsMeter)) this.#leave(socket, connection, Close.tooMany);
    else this.#host()?.send(encode(DATA, connection, message));
  }

  #fromHost(host: WebSocket, message: ArrayBuffer) {
    if (!this.#mayPass(this.#fromHostMeter)) {
      close(host, Close.tooMany);
      return;
    }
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

  override async webSocketClose(socket: WebSocket) {
    const peer = peerOf(socket);
    if (peer.connection !== null) {
      this.#host()?.send(encode(CLOSED, peer.connection));
      await this.#settle();
    } else if (!this.#host()) {
      this.#sockets("client").forEach((client) => close(client, Close.hostOffline));
      await this.#hold(peer.user, 0);
    }
  }

  override webSocketError(socket: WebSocket) {
    return this.webSocketClose(socket);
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
    const isAllowed = await this.#settle();
    const host = this.#host();
    if (!isAllowed && host) close(host, Close.tooMany);
  }

  #mayPass(meter: Meter) {
    return this.#user() === null || meter.take();
  }

  // Tells the account of the Host how many connections there are now.
  #settle() {
    const count = this.#sockets("client").length + this.#sockets("host").length;
    return this.#hold(this.#user(), count);
  }

  async #hold(user: string | null, connections: number) {
    if (user === null) return true;
    const duration = LEASE_ALARMS * this.env.SILENCE_LIMIT_MS;
    return exports.Account.getByName(user).hold(this.ctx.id.toString(), connections, duration);
  }

  // Null without a Host, and on a Relay that asks for no account.
  #user() {
    const host = this.#host();
    const peer = host && peerOf(host);
    return peer?.connection === null ? peer.user : null;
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

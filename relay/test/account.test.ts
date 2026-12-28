import assert from "node:assert/strict";
import { once } from "node:events";
import { request } from "node:http";
import { after, before, test } from "node:test";

import {
  Close,
  FRAMES_PER_SECOND,
  MAX_CLIENTS,
  MAX_CONNECTIONS,
  MAX_FRAME_BURST,
  MAX_ROOMS,
} from "../src/limits.ts";
import { AUDIENCE, createKey, issue, ISSUER, listenLocally } from "./issuer.ts";
import { createRoom, listen, startRelay } from "./relay.ts";

const key = createKey();
const PROTOCOL = "viiiv.relay.v1";
const SILENCE_LIMIT_MS = 2_500;

let relay: Awaited<ReturnType<typeof startRelay>>;
let auth: Record<string, string>;
let issuer: Awaited<ReturnType<typeof listenLocally>>;
before(async () => {
  issuer = await listenLocally((_, response) => {
    response.end(JSON.stringify({ keys: [key.jwk] }));
  });
  auth = {
    AUTH_JWKS_URL: `${issuer.url}/.well-known/jwks.json`,
    AUTH_ISSUER: ISSUER,
    AUTH_AUDIENCE: AUDIENCE,
  };
  relay = await startRelay({ SILENCE_LIMIT_MS, ...auth });
});
after(async () => {
  await relay.close();
  issuer.close();
});

type Room = ReturnType<typeof createRoom>;

// The status of an upgrade, which the WebSocket of a browser does not tell.
async function statusOf(token: string | undefined, room = createRoom(), headers = {}) {
  const url = `${relay.url.replace("ws", "http")}/host/${room.name}`;
  const asked = request(url, {
    headers: {
      Connection: "Upgrade",
      Upgrade: "websocket",
      "Sec-WebSocket-Version": "13",
      "Sec-WebSocket-Key": "dGhlIHNhbXBsZSBub25jZQ==",
      Authorization: `Bearer ${room.secret}`,
      ...(token !== undefined && { "Sec-WebSocket-Protocol": `${PROTOCOL}, viiiv.jwt.${token}` }),
      ...headers,
    },
  });
  asked.end();
  const answered = once(asked, "response").then(([response]) => {
    response.resume();
    return response.statusCode as number;
  });
  const upgraded = once(asked, "upgrade").then(([response, socket]) => {
    socket.destroy();
    return response.statusCode as number;
  });
  return Promise.race([answered, upgraded]);
}

const pings: ReturnType<typeof setInterval>[] = [];
after(() => pings.forEach(clearInterval));

async function open(url: string, options: unknown) {
  const socket = new WebSocket(url, options as string[]);
  const peer = listen(socket);
  await new Promise((resolve, reject) => {
    socket.addEventListener("open", resolve);
    socket.addEventListener("error", reject);
  });
  pings.push(setInterval(() => socket.readyState === WebSocket.OPEN && socket.send("ping"), 400));
  return {
    ...peer,
    async next() {
      for (;;) {
        // oxlint-disable-next-line no-await-in-loop
        const received = await peer.next();
        if (received !== "pong") return received;
      }
    },
  };
}

const host = (user: string, room = createRoom(), url = relay.url) =>
  open(`${url}/host/${room.name}`, {
    protocols: [PROTOCOL, `viiiv.jwt.${issue(key, { sub: user })}`],
    headers: { Authorization: `Bearer ${room.secret}` },
  });
const client = (room: Room, url = relay.url) => open(`${url}/client/${room.name}`, []);

async function until(isDone: () => Promise<boolean>) {
  const deadline = performance.now() + 10_000;
  // oxlint-disable-next-line no-await-in-loop
  while (!(await isDone())) {
    assert.ok(performance.now() < deadline);
    // oxlint-disable-next-line no-await-in-loop
    await new Promise((resolve) => setTimeout(resolve, 50));
  }
}

test("a Host needs a valid token and the secret of its room", async () => {
  const now = Math.floor(Date.now() / 1_000);
  const valid = issue(key, { sub: "status" });
  const [head, body, seal] = valid.split(".") as [string, string, string];
  assert.equal(await statusOf(undefined), 401);
  assert.equal(await statusOf(issue({ ...createKey(), kid: key.kid })), 401);
  assert.equal(await statusOf(issue(createKey())), 401);
  assert.equal(await statusOf(`${head}.${body}.${seal.slice(0, -4)}`), 401);
  assert.equal(await statusOf(`${head}.${body}.${seal}AAAA`), 401);
  assert.equal(await statusOf(issue(key, { exp: now - 1 })), 401);
  assert.equal(await statusOf(undefined, createRoom(), { "X-Viiiv-User": "status" }), 401);
  const room = createRoom();
  assert.equal(await statusOf(valid, { ...room, secret: createRoom().secret }), 403);
  assert.equal(await statusOf(valid), 101);
});

test("a device needs no token, but a Host", async () => {
  const room = createRoom();
  assert.equal(await (await client(room)).next(), `close ${Close.hostOffline}`);
  const server = await host("device", room);
  assert.equal(server.socket.protocol, PROTOCOL);
  const device = await client(room);
  const [, ...connection] = (await server.next()) as number[];
  device.socket.send(Uint8Array.of(7));
  assert.deepEqual(await server.next(), [0, ...connection, 7]);
});

test("a user has a number of rooms, and gets one back after leaving another", async () => {
  const rooms = Array.from({ length: MAX_ROOMS }, () => createRoom());
  const hosts = await Promise.all(rooms.map((room) => host("rooms", room)));
  const token = issue(key, { sub: "rooms" });
  assert.equal(await statusOf(token), 429);
  // The leases are renewed, so they do not run out while the rooms are in use.
  await new Promise((resolve) => setTimeout(resolve, 4 * SILENCE_LIMIT_MS));
  assert.equal(await statusOf(token), 429);
  assert.equal(await statusOf(issue(key, { sub: "other" })), 101);

  const again = await host("rooms", rooms[0]);
  assert.equal(await hosts[0]!.next(), `close ${Close.replaced}`);
  assert.equal(await statusOf(token), 429);
  again.socket.close();
  await until(async () => (await statusOf(token)) === 101);
});

test("a room that another user takes over does not count for the first anymore", async () => {
  const rooms = Array.from({ length: MAX_ROOMS }, () => createRoom());
  await Promise.all(rooms.map((room) => host("first", room)));
  await host("second", rooms[0]);
  await until(async () => (await statusOf(issue(key, { sub: "first" }))) === 101);
});

test("the devices of all rooms of a user count together", async () => {
  const rooms = [createRoom(), createRoom()] as const;
  await Promise.all(rooms.map((room) => host("connections", room)));
  const join = (room: Room, count: number) =>
    Promise.all(Array.from({ length: count }, () => client(room)));
  await join(rooms[0], MAX_CLIENTS);
  const others = await join(rooms[1], MAX_CONNECTIONS - MAX_CLIENTS - rooms.length);
  assert.equal(await (await client(rooms[1])).next(), `close ${Close.tooMany}`);
  assert.equal(await statusOf(issue(key, { sub: "connections" })), 429);
  others[0]!.socket.close();
  await until(async () => (await statusOf(issue(key, { sub: "connections" }))) === 101);
});

// A slow machine may take so long for the first frames that the Relay allows them all, so more follow.
function flood(socket: WebSocket, frame: Uint8Array<ArrayBuffer>) {
  const send = (count: number) => {
    for (let at = 0; at < count; at++) socket.send(frame);
  };
  send(2 * MAX_FRAME_BURST);
  const more = setInterval(() => send(2 * FRAMES_PER_SECOND), 1_000);
  const stop = () => clearInterval(more);
  socket.addEventListener("close", stop);
  return stop;
}

test("whoever sends too many frames is closed", async () => {
  // Pings wait behind the flood, so the short silence limit of the others could come first.
  const { url, close } = await startRelay(auth);
  try {
    const room = createRoom();
    const server = await host("frames", room, url);
    const device = await client(room, url);
    const stop = flood(device.socket, Uint8Array.of(9));
    assert.equal(await device.next(), `close ${Close.tooMany}`);
    stop();
    assert.equal(server.socket.readyState, WebSocket.OPEN);
    const closed = once(server.socket, "close");
    flood(server.socket, Uint8Array.of(9, 0, 0, 0, 0));
    await closed;
  } finally {
    await close();
  }
});

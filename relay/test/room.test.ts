import assert from "node:assert/strict";
import { after, before, test } from "node:test";

import { Close, MAX_CLIENTS, MAX_FRAME_BYTES } from "../src/limits.ts";
import { createRoom, listen, openDeadClient, startRelay } from "./relay.ts";

const DATA = 0;
const OPENED = 1;
const CLOSED = 2;

let relay: Awaited<ReturnType<typeof startRelay>>;
before(async () => {
  relay = await startRelay();
});
after(() => relay.close());

const closing = (code: number) => `close ${code}`;

const opened = async (socket: WebSocket) => {
  await new Promise((resolve, reject) => {
    socket.addEventListener("open", resolve);
    socket.addEventListener("error", reject);
  });
  return socket;
};

async function host(room = createRoom(), secret = room.secret, url = relay.url) {
  const headers = { Authorization: `Bearer ${secret}` };
  // Node takes headers, which the type of the browser does not know.
  const options = { headers } as unknown as string[];
  const socket = new WebSocket(`${url}/host/${room.name}`, options);
  return { room, ...listen(await opened(socket)) };
}

const client = async (room: { name: string }, url = relay.url) =>
  listen(await opened(new WebSocket(`${url}/client/${room.name}`)));

type Peer = ReturnType<typeof listen>;

async function join(server: Peer & { room: { name: string } }) {
  const peer = await client(server.room);
  for (;;) {
    // The room also reports clients that it has just turned away.
    // oxlint-disable-next-line no-await-in-loop
    const [type, ...connection] = (await server.next()) as number[];
    if (type === OPENED) return { ...peer, connection };
    assert.equal(type, CLOSED);
  }
}

async function untilClosed(server: Peer) {
  // Pongs may come before.
  // oxlint-disable-next-line no-await-in-loop
  for (;;) if (((await server.next()) as number[])[0] === CLOSED) return;
}

const bytes = (...values: number[]) => Uint8Array.from(values);

test("frames go only between the Host and the one client they are for", async () => {
  const server = await host();
  const [first, second] = [await join(server), await join(server)];
  assert.notDeepEqual(first.connection, second.connection);
  first.socket.send(bytes(7, 8));
  assert.deepEqual(await server.next(), [DATA, ...first.connection, 7, 8]);
  server.socket.send(bytes(DATA, ...second.connection, 9));
  assert.deepEqual(await second.next(), [9]);
  assert.ok(first.isQuiet());

  server.socket.send(bytes(CLOSED, ...second.connection));
  assert.deepEqual(await second.next(), closing(Close.refused));
  const left = await join(server);
  left.socket.close();
  assert.deepEqual(await server.next(), [CLOSED, ...left.connection]);
});

test("only the holder of the secret hosts a room", async () => {
  const { room } = await host();
  await assert.rejects(host(room, createRoom().secret));
  await assert.rejects(host(room, "short"));
  const response = await fetch(`${relay.url.replace("ws", "http")}/client/${room.name}`);
  assert.equal(response.status, 426);
  assert.equal((await fetch(`${relay.url.replace("ws", "http")}/other`)).status, 404);
});

test("a client learns that the Host is away, and that it left", async () => {
  const room = createRoom();
  assert.deepEqual(await (await client(room)).next(), closing(Close.hostOffline));
  const server = await host(room);
  const peer = await join(server);
  server.socket.close();
  assert.deepEqual(await peer.next(), closing(Close.hostOffline));
});

test("a client without a Host sets no alarm", async () => {
  const room = createRoom();
  assert.deepEqual(await (await client(room)).next(), closing(Close.hostOffline));
  assert.equal(await relay.hasAlarmed(room.name), false);
  await host(room);
  assert.equal(await relay.hasAlarmed(room.name), true);
});

test("a visitor that comes too often is turned away before a room is made", async () => {
  const { url, close } = await startRelay({}, 2);
  try {
    const { room } = await host(createRoom(), undefined, url);
    await client(room, url);
    await assert.rejects(client(room, url));
    await assert.rejects(host(createRoom(), undefined, url));
  } finally {
    await close();
  }
});

test("a new Host takes over the room", async () => {
  const old = await host();
  const peer = await join(old);
  const current = await host(old.room);
  assert.deepEqual(await old.next(), closing(Close.replaced));
  assert.deepEqual(await peer.next(), closing(Close.hostOffline));
  const next = await join({ ...current, room: old.room });
  next.socket.send(bytes(1));
  assert.deepEqual(await current.next(), [DATA, ...next.connection, 1]);
});

test("frames and rooms have a limit", async () => {
  const server = await host();
  const peer = await join(server);
  peer.socket.send(new Uint8Array(MAX_FRAME_BYTES));
  assert.equal(((await server.next()) as number[]).length, MAX_FRAME_BYTES + 5);
  peer.socket.send(new Uint8Array(MAX_FRAME_BYTES + 1));
  assert.deepEqual(await server.next(), [CLOSED, ...peer.connection]);
  assert.deepEqual(await peer.next(), closing(Close.tooLarge));

  const peers = [];
  for (let at = 0; at < MAX_CLIENTS; at++) {
    // oxlint-disable-next-line no-await-in-loop
    peers.push(await join(server));
  }
  assert.deepEqual(await (await client(server.room)).next(), closing(Close.tooMany));
  server.socket.send(new Uint8Array(MAX_FRAME_BYTES + 6));
  assert.deepEqual(await peers[0]!.next(), closing(Close.hostOffline));
});

test("a silent connection is closed, one that sends pings stays", async () => {
  const limited = await startRelay({ SILENCE_LIMIT_MS: 1_000 });
  try {
    const server = await host(createRoom(), undefined, limited.url);
    const ping = setInterval(() => server.socket.send("ping"), 200);
    const silent = await client(server.room, limited.url);
    assert.deepEqual(await silent.next(), closing(Close.timeout));
    clearInterval(ping);
    assert.equal(server.socket.readyState, WebSocket.OPEN);
  } finally {
    await limited.close();
  }
});

test("a client that never answers does not keep others from being closed in time", async () => {
  const limited = await startRelay({ SILENCE_LIMIT_MS: 500 });
  const server = await host(createRoom(), undefined, limited.url);
  const ping = setInterval(() => server.socket.send("ping"), 100);
  const dead = await openDeadClient(limited.url, server.room.name);
  try {
    await untilClosed(server);
    // The alarms after this meet the dead connection, which is still closing.
    await new Promise((resolve) => setTimeout(resolve, 3_000));
    const from = performance.now();
    const silent = await client(server.room, limited.url);
    assert.deepEqual(await silent.next(), closing(Close.timeout));
    assert.ok(performance.now() - from < 2_000);
  } finally {
    clearInterval(ping);
    dead.destroy();
    await limited.close();
  }
});

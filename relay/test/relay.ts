import { createHash, randomBytes } from "node:crypto";
import { once } from "node:events";
import { readFile } from "node:fs/promises";
import { connect } from "node:net";

import { createTestHarness } from "wrangler";

// What `cf build` makes of cloudflare.config.ts, which the harness cannot read itself.
const BUILT = `${import.meta.dirname}/../.cloudflare/output/v1/workers/default`;

export async function startRelay(
  vars: Record<string, number | string> = {},
  // How many connections a visitor may open in a minute.
  limit?: number,
) {
  const built = JSON.parse(await readFile(`${BUILT}/worker.config.json`, "utf8"));
  const config = {
    name: built.name,
    main: `bundle/${built.manifest.mainModule}`,
    no_bundle: true,
    compatibility_date: built.compatibilityDate,
    compatibility_flags: built.compatibilityFlags,
    exports: built.exports,
    vars: { SILENCE_LIMIT_MS: built.env.SILENCE_LIMIT_MS.value, ...vars },
    ...(limit !== undefined && {
      ratelimits: [
        { name: "RATE_LIMITER", namespace_id: "1", simple: { limit, period: 60 as const } },
      ],
    }),
  };
  const server = createTestHarness({ root: BUILT, workers: [{ config }] });
  const { url } = await server.listen();
  return {
    url: url.origin.replace(/^http/, "ws"),
    // Setting an alarm makes the table for it, which nothing else in a room does.
    async hasAlarmed(name: string) {
      const storage = await server.getWorker().getDurableObjectStorage("Room", { name });
      const tables = await storage.exec("SELECT name FROM sqlite_master");
      return tables.some((table) => table["name"] === "_cf_METADATA");
    },
    close: () => server.close(),
  };
}

export function createRoom() {
  const secret = randomBytes(32);
  return {
    secret: secret.toString("base64url"),
    name: createHash("sha256").update(secret).digest("base64url"),
  };
}

// A phone out of reach: it neither sends anything nor answers the end of its connection.
export async function openDeadClient(url: string, room: string) {
  const { hostname, port } = new URL(url);
  const socket = connect(Number(port), hostname);
  const lines = [
    `GET /client/${room} HTTP/1.1`,
    `Host: ${hostname}:${port}`,
    "Connection: Upgrade",
    "Upgrade: websocket",
    "Sec-WebSocket-Version: 13",
    `Sec-WebSocket-Key: ${randomBytes(16).toString("base64")}`,
  ];
  socket.write(`${lines.join("\r\n")}\r\n\r\n`);
  const [answer] = await once(socket, "data");
  if (!String(answer).includes(" 101 ")) throw new Error(String(answer));
  return socket;
}

const noop = () => {};

// Collects what arrives, so that a test can wait for it in order.
export function listen(socket: WebSocket) {
  socket.binaryType = "arraybuffer";
  const received: unknown[] = [];
  let wake = noop;
  const push = (item: unknown) => {
    received.push(item);
    wake();
  };
  socket.addEventListener("message", ({ data }) =>
    push(typeof data === "string" ? data : [...new Uint8Array(data as ArrayBuffer)]),
  );
  return {
    socket,
    async next() {
      while (received.length === 0) {
        const { promise, resolve } = Promise.withResolvers<void>();
        wake = resolve;
        // oxlint-disable-next-line no-await-in-loop
        await promise;
      }
      return received.shift();
    },
    isQuiet: () => received.length === 0,
  };
}

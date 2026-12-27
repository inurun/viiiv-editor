import { Room, type RoomEnv } from "./room.ts";

export { Room };

type Env = RoomEnv & { ROOMS: DurableObjectNamespace<Room> };

const PATH = /^\/(host|client)\/([\w-]{43})$/;

async function roomOf(secret: string) {
  const bytes = Uint8Array.fromBase64(secret, { alphabet: "base64url" });
  const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", bytes));
  return digest.toBase64({ alphabet: "base64url", omitPadding: true });
}

// The name of a room is the hash of a secret, so only the Host that made the secret can host the room.
async function isHostOf(room: string, request: Request) {
  const secret = /^Bearer ([\w-]{43})$/.exec(request.headers.get("Authorization") ?? "")?.[1];
  return secret !== undefined && (await roomOf(secret)) === room;
}

export default {
  async fetch(request, env) {
    const [, role, room] = PATH.exec(new URL(request.url).pathname) ?? [];
    if (role === undefined || room === undefined) return new Response(null, { status: 404 });
    if (request.headers.get("Upgrade") !== "websocket") return new Response(null, { status: 426 });
    if (role === "host" && !(await isHostOf(room, request))) {
      return new Response(null, { status: 403 });
    }
    return env.ROOMS.getByName(room).fetch(request);
  },
} satisfies ExportedHandler<Env>;

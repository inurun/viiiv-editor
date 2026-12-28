import { exports } from "cloudflare:workers";

import { Account } from "./account.ts";
import { tokenOf, verifyWith, type AuthEnv } from "./auth.ts";
import { KeysUnavailable } from "./keys.ts";
import { Room, USER_HEADER, type RoomEnv } from "./room.ts";
import { mayEnter, type VisitorEnv } from "./visitors.ts";

export { Account, Room };

type Env = RoomEnv & AuthEnv & VisitorEnv;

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

// Null on a Relay that asks for no account.
async function userOf(request: Request, env: Env) {
  const { AUTH_JWKS_URL = "", AUTH_ISSUER = "", AUTH_AUDIENCE = "" } = env;
  if (AUTH_JWKS_URL === "") return null;
  const token = tokenOf(request);
  const user =
    token === undefined
      ? null
      : await verifyWith({ AUTH_JWKS_URL, AUTH_ISSUER, AUTH_AUDIENCE }, token);
  return user ?? new Response(null, { status: 401 });
}

export default {
  async fetch(request, env) {
    const [, role, room] = PATH.exec(new URL(request.url).pathname) ?? [];
    if (role === undefined || room === undefined) return new Response(null, { status: 404 });
    if (request.headers.get("Upgrade") !== "websocket") return new Response(null, { status: 426 });
    // Comes before everything that costs something, such as making a room.
    if (!(await mayEnter(request, env))) {
      return new Response(null, { status: 429, headers: { "Retry-After": "60" } });
    }
    const headers = new Headers(request.headers);
    headers.delete(USER_HEADER);
    // A device has no account. It gets in only where a Host is, and counts for the user of that Host.
    if (role === "host") {
      try {
        const user = await userOf(request, env);
        if (user instanceof Response) return user;
        if (user !== null) headers.set(USER_HEADER, user);
      } catch (error) {
        if (error instanceof KeysUnavailable) return new Response(null, { status: 503 });
        throw error;
      }
      if (!(await isHostOf(room, request))) return new Response(null, { status: 403 });
    }
    return exports.Room.getByName(room).fetch(new Request(request, { headers }));
  },
} satisfies ExportedHandler<Env>;

import { json } from "node:stream/consumers";

import { AUDIENCE, createKey, issue, ISSUER, listenLocally } from "../issuer.ts";

export const CODE = "012345";
// What the cloud itself accepts. No Relay may take such a token.
const CLOUD_AUDIENCE = "viiiv";

const subjectOf = (bearer: string): string =>
  JSON.parse(Buffer.from(bearer.split(".")[1]!, "base64url").toString()).sub;

// Issues accounts like the cloud of viiiv, one for each address.
export async function startCloud() {
  const key = createKey();
  const sessions = new Map<string, string>();
  const tokens: string[] = [];
  const plans = new Map<string, string>();
  const challenges = new Map<string, string>();

  const user = (email: string) => ({ id: email, email, plan: plans.get(email) ?? "free" });
  function enter(email: string) {
    const access = issue(key, { aud: CLOUD_AUDIENCE, sub: email, jti: `${tokens.length}` });
    const refresh = `refresh-${tokens.length}`;
    sessions.set(refresh, email);
    tokens.push(access, refresh);
    return {
      access_token: access,
      token_type: "Bearer",
      expires_in: 900,
      refresh_token: refresh,
      refresh_expires_in: 5_184_000,
      user: user(email),
    };
  }

  const paths: Record<string, (body: Record<string, string>, bearer: string) => unknown> = {
    "/.well-known/jwks.json": () => ({ keys: [key.jwk] }),
    "/v1/auth/email/start"({ email }) {
      const id = `challenge-${challenges.size}`;
      challenges.set(id, email!);
      return { status: "sent", challenge_id: id, expires_in: 600 };
    },
    "/v1/auth/email/verify"({ challenge_id: id, code }) {
      const email = challenges.get(id!);
      return email !== undefined && code === CODE ? enter(email) : "invalid_code";
    },
    "/v1/auth/relay-token"(_, bearer) {
      const token = issue(key, { sub: subjectOf(bearer), jti: `${tokens.length}` });
      tokens.push(token);
      return { relay_token: token, token_type: "Bearer", expires_in: 900 };
    },
    "/v1/auth/refresh"({ refresh_token: token }) {
      const email = sessions.get(token!);
      sessions.delete(token!);
      return email ? enter(email) : "refresh_token_reused";
    },
    "/v1/auth/me"(_, bearer) {
      return user(subjectOf(bearer));
    },
    "/v1/auth/logout"({ refresh_token: token }) {
      sessions.delete(token!);
      return { status: "logged_out" };
    },
  };
  const server = await listenLocally(async (request, response) => {
    const body = request.headers["content-type"] ? await json(request) : {};
    const answer = paths[request.url!]!(
      body as Record<string, string>,
      request.headers.authorization ?? "",
    );
    const isRefused = typeof answer === "string";
    response.writeHead(isRefused ? 401 : 200, { "Content-Type": "application/json" });
    response.end(JSON.stringify(isRefused ? { error: { code: answer, message: "" } } : answer));
  });
  return {
    ...server,
    tokens,
    subscribe: (email: string) => plans.set(email, "pro"),
    // What a Relay needs to know to accept these accounts.
    relayVars: {
      AUTH_JWKS_URL: `${server.url}/.well-known/jwks.json`,
      AUTH_ISSUER: ISSUER,
      AUTH_AUDIENCE: AUDIENCE,
    },
  };
}

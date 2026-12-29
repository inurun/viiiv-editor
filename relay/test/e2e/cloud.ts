import { createHash } from "node:crypto";
import { text } from "node:stream/consumers";

import { AUDIENCE, createKey, issue, ISSUER, listenLocally } from "../issuer.ts";

// What the API accepts. No Relay may take such a token.
const API_AUDIENCE = "https://api.viiiv.inurun.work";
const AUTHORIZE = "/api/auth/oauth2/authorize";
const NOBODY = { status: 400, body: { error: "invalid_grant", error_description: "" } };

type Client = { id: string; email: string };

// Signs people in like the sign-in server of viiiv, but asks nobody for anything.
export async function startCloud() {
  const key = createKey();
  const sessions = new Map<string, Client>();
  const codes = new Map<string, { asked: URLSearchParams; email: string }>();
  const tokens: string[] = [];
  const plans = new Map<string, string>();

  function enter(client: Client, resource: string) {
    const { id, email } = client;
    const plan = plans.get(email) ?? "free";
    const isApi = resource === API_AUDIENCE;
    const claims = { aud: resource, sub: email, client_id: id, azp: id, ...(isApi && { plan }) };
    const access = issue(key, claims);
    const refreshToken = `refresh-${tokens.length}`;
    sessions.set(refreshToken, client);
    tokens.push(access, refreshToken);
    const user = { id: email, email, plan, created_at: "2026-01-01T00:00:00.000Z" };
    const body = {
      access_token: access,
      token_type: "Bearer",
      expires_in: 900,
      refresh_token: refreshToken,
      scope: "offline_access",
      user,
    };
    return { status: 200, body };
  }

  function exchange(form: URLSearchParams) {
    const code = codes.get(form.get("code")!);
    codes.delete(form.get("code")!);
    if (!code) return NOBODY;
    const { asked, email } = code;
    const challenge = createHash("sha256").update(form.get("code_verifier")!).digest("base64url");
    const isSame = ["client_id", "redirect_uri"].every(
      (name) => asked.get(name) === form.get(name),
    );
    if (!isSame || asked.get("code_challenge") !== challenge) return NOBODY;
    if (!asked.getAll("resource").includes(form.get("resource")!)) return NOBODY;
    return enter({ id: form.get("client_id")!, email }, form.get("resource")!);
  }

  function refresh(form: URLSearchParams) {
    const session = sessions.get(form.get("refresh_token")!);
    sessions.delete(form.get("refresh_token")!);
    if (session?.id !== form.get("client_id")) return NOBODY;
    return enter(session!, form.get("resource")!);
  }

  const answer = (path: string, form: URLSearchParams) => {
    switch (path) {
      case "/.well-known/jwks.json":
        return { status: 200, body: { keys: [key.jwk] } };
      case "/api/auth/oauth2/token":
        return form.get("grant_type") === "refresh_token" ? refresh(form) : exchange(form);
      case "/api/auth/oauth2/revoke":
        sessions.delete(form.get("token")!);
        return { status: 200, body: {} };
      default:
        return { status: 404, body: {} };
    }
  };

  const server = await listenLocally(async (request, response) => {
    const { status, body } = answer(request.url!, new URLSearchParams(await text(request)));
    response.writeHead(status, { "Content-Type": "application/json" });
    response.end(JSON.stringify(body));
  });
  return {
    ...server,
    tokens,
    subscribe: (email: string) => plans.set(email, "pro"),
    // Where the browser goes back to after the person has signed in on this page.
    enter(page: string, email: string) {
      const { origin, pathname, searchParams: asked } = new URL(page);
      if (origin !== server.url || pathname !== AUTHORIZE)
        throw new Error(`not to sign in: ${page}`);
      const code = `code-${codes.size}-${tokens.length}`;
      codes.set(code, { asked, email });
      const result = new URLSearchParams({ code, state: asked.get("state")!, iss: server.url });
      return `${asked.get("redirect_uri")}?${result}`;
    },
    // What a Relay needs to know to accept these accounts.
    relayVars: {
      AUTH_JWKS_URL: `${server.url}/.well-known/jwks.json`,
      AUTH_ISSUER: ISSUER,
      AUTH_AUDIENCE: AUDIENCE,
    },
  };
}

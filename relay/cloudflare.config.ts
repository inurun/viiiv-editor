import { bindings, defineConfig, exports } from "cf/config";

import * as entrypoint from "./src/index.ts" with { type: "cf-worker" };

const { AUTH_JWKS_URL = "", AUTH_ISSUER = "", AUTH_AUDIENCE = "", RELAY_OPEN = "" } = process.env;
// `cf deploy` names no mode, and a Worker of these modes cannot replace a deployed Relay.
const LOCAL_MODES = ["development", "test"];

if (AUTH_JWKS_URL === "" && AUTH_ISSUER + AUTH_AUDIENCE !== "") {
  throw new Error("AUTH_JWKS_URL is missing, so the Relay would be open to everybody");
}

export default defineConfig(({ mode = "" }) => {
  const isLocal = LOCAL_MODES.includes(mode);
  if (AUTH_JWKS_URL === "" && RELAY_OPEN !== "1" && !isLocal) {
    throw new Error("Set AUTH_JWKS_URL, or RELAY_OPEN=1 to let everybody use the Relay");
  }
  return {
    worker: {
      name: isLocal ? "viiiv-relay-local" : "viiiv-relay",
      entrypoint,
      compatibilityDate: "2026-12-01",
      // The keys may come from another Worker on the same workers.dev subdomain.
      compatibilityFlags: ["global_fetch_strictly_public"],
      env: {
        SILENCE_LIMIT_MS: bindings.json(60_000),
        AUTH_JWKS_URL: bindings.text(AUTH_JWKS_URL),
        AUTH_ISSUER: bindings.text(AUTH_ISSUER),
        AUTH_AUDIENCE: bindings.text(AUTH_AUDIENCE),
      },
      exports: {
        Room: exports.durableObject({ storage: "sqlite" }),
        Account: exports.durableObject({ storage: "sqlite" }),
      },
    },
  };
});

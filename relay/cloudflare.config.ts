import { bindings, defineConfig, exports } from "cf/config";

import * as entrypoint from "./src/index.ts" with { type: "cf-worker" };

const { AUTH_JWKS_URL = "", AUTH_ISSUER = "", AUTH_AUDIENCE = "" } = process.env;

if (AUTH_JWKS_URL === "" && AUTH_ISSUER + AUTH_AUDIENCE !== "") {
  throw new Error("AUTH_JWKS_URL is missing, so the Relay would be open to everybody");
}

export default defineConfig({
  worker: {
    name: "viiiv-relay",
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
});

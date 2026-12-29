import { bindings, defineConfig, exports } from "cf/config";

import * as entrypoint from "./src/index.ts" with { type: "cf-worker" };

// `cf deploy` names no mode by itself, and a Worker of these modes cannot replace a deployed Relay.
const LOCAL_MODES = ["development", "test"];

// The constants of the clients are in crates/viiiv-host/src/account and crates/viiiv-remote/src/remote.rs.
const OFFICIAL = {
  AUTH_JWKS_URL: "https://auth.viiiv.inurun.work/.well-known/jwks.json",
  AUTH_ISSUER: "https://auth.viiiv.inurun.work",
  AUTH_AUDIENCE: "https://relay.viiiv.inurun.work",
  RELAY_DOMAIN: "relay.viiiv.inurun.work",
};

export default defineConfig(({ mode = "" }) => {
  const isLocal = LOCAL_MODES.includes(mode);
  const settings: NodeJS.ProcessEnv = mode === "official" ? OFFICIAL : process.env;
  const { AUTH_JWKS_URL = "", AUTH_ISSUER = "", AUTH_AUDIENCE = "" } = settings;
  const { RELAY_DOMAIN = "", RELAY_OPEN = "" } = settings;
  const auth = [AUTH_JWKS_URL, AUTH_ISSUER, AUTH_AUDIENCE];
  if (auth.includes("") && auth.some((value) => value !== "")) {
    throw new Error("Set all of AUTH_JWKS_URL, AUTH_ISSUER and AUTH_AUDIENCE, or none of them");
  }
  if (AUTH_JWKS_URL === "" && RELAY_OPEN !== "1" && !isLocal) {
    throw new Error("Set AUTH_JWKS_URL, or RELAY_OPEN=1 to let everybody use the Relay");
  }
  return {
    worker: {
      name: isLocal ? "viiiv-relay-local" : "viiiv-relay",
      entrypoint,
      compatibilityDate: "2026-12-01",
      // The keys may come from another Worker of the same zone or workers.dev subdomain.
      compatibilityFlags: ["global_fetch_strictly_public"],
      domains: RELAY_DOMAIN === "" || isLocal ? [] : [RELAY_DOMAIN],
      workersDev: RELAY_DOMAIN === "",
      env: {
        SILENCE_LIMIT_MS: bindings.json(60_000),
        AUTH_JWKS_URL: bindings.text(AUTH_JWKS_URL),
        AUTH_ISSUER: bindings.text(AUTH_ISSUER),
        AUTH_AUDIENCE: bindings.text(AUTH_AUDIENCE),
        RATE_LIMITER: isLocal
          ? undefined
          : bindings.rateLimit({ namespace: "48201", simple: { limit: 120, period: 60 } }),
      },
      exports: {
        Room: exports.durableObject({ storage: "sqlite" }),
        Account: exports.durableObject({ storage: "sqlite" }),
      },
    },
  };
});

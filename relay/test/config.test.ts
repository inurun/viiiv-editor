import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { test } from "node:test";

test("a Relay for everybody is not deployed by accident", () => {
  const { AUTH_JWKS_URL: _, RELAY_OPEN: __, ...env } = process.env;
  const { status, stderr, stdout } = spawnSync("pnpm", ["exec", "cf", "deploy", "--dry-run"], {
    cwd: `${import.meta.dirname}/..`,
    encoding: "utf8",
    env,
    shell: process.platform === "win32",
  });
  assert.notEqual(status, 0);
  assert.match(stdout + stderr, /RELAY_OPEN=1/);
});

import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { test } from "node:test";

const NAMES = ["AUTH_JWKS_URL", "AUTH_ISSUER", "AUTH_AUDIENCE", "RELAY_DOMAIN", "RELAY_OPEN"];

function deploy(given: NodeJS.ProcessEnv) {
  const env = { ...process.env };
  for (const name of NAMES) delete env[name];
  const options = {
    cwd: `${import.meta.dirname}/..`,
    env: { ...env, ...given },
    shell: process.platform === "win32",
  };
  return new Promise<{ isRefused: boolean; output: string }>((resolve) =>
    execFile("pnpm", ["exec", "cf", "deploy", "--dry-run"], options, (error, stdout, stderr) =>
      resolve({ isRefused: error !== null, output: stdout + stderr }),
    ),
  );
}

test("a Relay for everybody is not deployed by accident", async () => {
  const { isRefused, output } = await deploy({});
  assert.ok(isRefused);
  assert.match(output, /RELAY_OPEN=1/);
});

test("a Relay that asks for accounts knows whose tokens it takes and what they are for", async () => {
  const all = {
    AUTH_JWKS_URL: "https://issuer.example/jwks.json",
    AUTH_ISSUER: "https://issuer.example",
    AUTH_AUDIENCE: "relay",
  };
  const partly = Object.keys(all).map((missing) => deploy({ ...all, [missing]: "" }));
  for (const { isRefused, output } of await Promise.all(partly)) {
    assert.ok(isRefused);
    assert.match(output, /Set all of AUTH_JWKS_URL/);
  }
});

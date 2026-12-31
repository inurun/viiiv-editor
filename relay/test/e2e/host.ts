import { execFileSync, spawn } from "node:child_process";
import { createHash, generateKeyPairSync, randomBytes, sign } from "node:crypto";
import { mkdtemp, readdir, readFile, rm, writeFile } from "node:fs/promises";
import { createServer } from "node:http";
import type { AddressInfo } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createInterface } from "node:readline";

import type { Role, ScriptKey } from "@viiiv/client";
import type { Text } from "@viiiv/i18n";

const ROOT = join(import.meta.dirname, "../../..");
const EXE = process.platform === "win32" ? ".exe" : "";
const HOST = join(ROOT, `target/debug/examples/host${EXE}`);
const CLI = join(ROOT, `target/debug/viiiv${EXE}`);
const PLUGIN = join(ROOT, "target/wasm32-unknown-unknown/plugin/hostile_plugin.wasm");

type View = {
  link: { state: string; reason?: Text };
  devices: { id: string; name: string; isConnected: boolean; role: string }[];
  offer: { code: string; seconds: number } | null;
};
export type Grant = {
  role: Role;
  scope:
    | { type: "allProjects" }
    | { type: "projects"; ids: string[] }
    | { type: "scripts"; ids: ScriptKey[] };
};
type Window = { total: number; rows: { id: number; text: string }[] };

// Tests never ask GitHub.
const NOWHERE = "http://127.0.0.1:1/plugins.json";

// The real Host in its own process, without a window.
export async function startHost(relay: string, rows: number, env: NodeJS.ProcessEnv = {}) {
  const dir = await mkdtemp(join(tmpdir(), "viiiv-e2e-"));

  async function launch() {
    const child = spawn(HOST, [relay, dir, `${rows}`], {
      stdio: ["pipe", "pipe", "inherit"],
      env: { ...process.env, VIIIV_CATALOG_URL: NOWHERE, ...env },
    });
    const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
    let last: Promise<unknown> = Promise.resolve();
    const run = <T>(command: string) => {
      const answer = last.then(async () => {
        child.stdin.write(`${command}\n`);
        const { value } = await lines.next();
        const parsed = JSON.parse(value ?? '{ "error": "the Host is gone" }');
        if (parsed.error) throw new Error(parsed.error);
        return parsed as T;
      });
      last = answer.catch(() => {});
      return answer;
    };
    const stop = async () => {
      const ended = new Promise((resolve) => child.once("exit", resolve));
      child.kill();
      await ended;
    };
    const view = () => run<View>("view");
    await until(async () => ["online", "signedOut"].includes((await view()).link.state));
    return { run, stop, view };
  }

  let host = await launch();
  return {
    settings: async () => JSON.parse(await readFile(join(dir, "remote.json"), "utf8")),
    // All that the Script keeps on disk.
    async persisted() {
      const files = await readdir(dir, { recursive: true });
      const kept = files.filter((file) => file.endsWith(".jsonl"));
      return (await Promise.all(kept.map((file) => readFile(join(dir, file), "utf8")))).join("");
    },
    run: <T = View>(command: string) => host.run<T>(command),
    view: () => host.view(),
    rows: async (start: number, count: number) => host.run<Window>(`rows ${start} ${count}`),
    // Everything is shared unless `grant` says less.
    async offer(grant?: Grant) {
      const { offer } = await host.run<View>(`offer ${grant ? JSON.stringify(grant) : ""}`);
      return offer!.code;
    },
    async restart() {
      await host.stop();
      host = await launch();
    },
    async close() {
      await host.stop();
      await rm(dir, { recursive: true, force: true });
    },
  };
}

export type Host = Awaited<ReturnType<typeof startHost>>;

export async function until(isDone: () => boolean | Promise<boolean>, limitMs = 10_000) {
  const deadline = performance.now() + limitMs;
  // oxlint-disable-next-line no-await-in-loop
  while (!(await isDone())) {
    if (performance.now() > deadline) throw new Error(`not done: ${isDone}`);
    // oxlint-disable-next-line no-await-in-loop
    await new Promise((resolve) => setTimeout(resolve, 2));
  }
}

const SOUND = Buffer.alloc(300_000, "RIFF sound ");

const mora = (text: string, pitch: number) => ({ text, pitch });

// Answers like VOICEVOX Engine.
export async function startEngine() {
  const answers: Record<string, unknown> = {
    "/speakers": Array.from({ length: 60 }, (_, at) => ({
      name: `話者${at + 1}`,
      styles: [{ name: "ノーマル", id: at + 1, type: "talk" }],
    })),
    "/audio_query": {
      accent_phrases: [{ moras: [mora("ア", 5), mora("ス", 5.5)] }],
      speedScale: 1,
    },
  };
  const server = createServer((request, response) => {
    const { pathname } = new URL(request.url!, "http://localhost");
    request.resume().on("end", () => {
      response.end(pathname === "/synthesis" ? SOUND : JSON.stringify(answers[pathname]));
    });
  });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  const { port } = server.address() as AddressInfo;
  return { origin: `http://127.0.0.1:${port}`, sound: SOUND, close: () => server.close() };
}

const base64 = (...parts: Uint8Array[]) => Buffer.concat(parts).toString("base64");

// Signs like `tauri signer`, which puts what minisign writes into Base64.
function createSigner() {
  const { privateKey, publicKey } = generateKeyPairSync("ed25519");
  const id = randomBytes(8);
  const key = Buffer.from(publicKey.export({ format: "jwk" }).x!, "base64url");
  const wrap = (...lines: string[]) => base64(Buffer.from(`${lines.join("\n")}\n`));
  return {
    publicKey: wrap("untrusted comment: test", base64(Buffer.from("Ed"), id, key)),
    sign(text: string) {
      const comment = "test";
      const signature = sign(null, createHash("blake2b512").update(text).digest(), privateKey);
      const whole = sign(null, Buffer.concat([signature, Buffer.from(comment)]), privateKey);
      return wrap(
        "untrusted comment: test",
        base64(Buffer.from("ED"), id, signature),
        `trusted comment: ${comment}`,
        base64(whole),
      );
    },
  };
}

// Offers one release of the test plugin, which is in crates/viiiv-plugin-check/tests/hostile.
export async function startCatalog() {
  const files = new Map<string, string | Buffer>();
  const signer = createSigner();
  let asked: (() => void) | undefined;
  let released: Promise<void> = Promise.resolve();
  const server = createServer(async ({ url }, response) => {
    const body = files.get(url!);
    if (url!.endsWith(".wasm")) {
      asked?.();
      await released;
    }
    response.writeHead(body === undefined ? 404 : 200).end(body);
  });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  const { port } = server.address() as AddressInfo;
  const origin = `http://127.0.0.1:${port}`;
  return {
    env: {
      VIIIV_CATALOG_URL: `${origin}/plugins.json`,
      VIIIV_CATALOG_PUBKEY: signer.publicKey,
    },
    async release(release: string, version: string) {
      const dir = await mkdtemp(join(tmpdir(), "viiiv-pack-"));
      const [module, packed] = [join(dir, "module.wasm"), join(dir, "plugin.wasm")];
      const built = await readFile(PLUGIN);
      built.write(`flaw=${release.padEnd(19)}`, built.indexOf("flaw=none"));
      await writeFile(module, built);
      execFileSync(CLI, ["plugin", "pack", module, packed], { stdio: "ignore" });
      const wasm = await readFile(packed);
      await rm(dir, { recursive: true });
      const plugin = {
        id: "com.example.hostile",
        version,
        tier: "verified",
        name: "Test",
        description: "For tests",
        url: `${version}.wasm`,
        sha256: createHash("sha256").update(wasm).digest("hex"),
      };
      files.set(`/${version}.wasm`, wasm);
      const catalog = JSON.stringify({ format: 1, plugins: [plugin] });
      files.set("/plugins.json", catalog);
      files.set("/plugins.json.sig", signer.sign(catalog));
      return `${origin}/${version}.wasm`;
    },
    unsign: () => files.delete("/plugins.json.sig"),
    // Holds plugins back from now on. `isAsked` ends when the Host wants one.
    hold() {
      const { promise, resolve } = Promise.withResolvers<void>();
      const isAsked = new Promise<void>((tell) => {
        asked = tell;
      });
      released = promise;
      return { isAsked, release: resolve };
    },
    break: (version: string) => files.set(`/${version}.wasm`, "something else"),
    close: () => server.close(),
  };
}

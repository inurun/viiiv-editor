import type { Panel, SurfaceView } from "@viiiv/client";
import { afterEach, expect, test, vi } from "vitest";
import { build } from "vite";

import { ipc, manager, scriptIpc, type News, type ScriptIpc } from "../src/ipc";

const tauri = vi.hoisted(() => vi.fn(async () => {}));
vi.mock("@tauri-apps/api/core", () => ({ invoke: tauri, Channel: vi.fn() }));

afterEach(() => {
  vi.unstubAllGlobals();
  vi.unstubAllEnvs();
});

const inspector = (row: number): SurfaceView => ({ surface: "inspector", row });

async function newScript(name: string) {
  await ipc.createScript(name);
  return scriptIpc(name);
}

test("the development Host edits, searches, undoes and redoes outside Tauri", async () => {
  const script = await newScript("test");
  const texts = async () => (await script.window(0, 10)).rows.map((row) => row.text);
  const speaker = async (row: number) => {
    const node = nodeOf(await script.panel(inspector(row)), "viiiv.plain-speaker", "text");
    return node?.kind === "text" ? node.text : undefined;
  };
  const first = await script.insertRow(null, "line", "a");
  const last = await script.insertRow(null, "line", "c");
  await script.insertRow(first, "line", "b");
  await script.setText(last, "d", 0);
  await script.act(inspector(last), "viiiv.plain-speaker", "話者 A", 0);
  expect(await speaker(last)).toBe("話者 A");
  await script.act(inspector(last), "viiiv.plain-speaker", "clear", 0);
  await script.deleteRow(first, 0);
  await script.flush();
  expect(await texts()).toEqual(["b", "d"]);
  expect(await script.search("d")).toEqual([{ index: 1, id: last, text: "d" }]);
  await expect(script.deleteRow(first, 0)).rejects.toBe(`row ${first} does not exist`);

  for (let step = 0; step < 7; step++) await script.undo();
  expect(await texts()).toEqual([]);
  for (let step = 0; step < 7; step++) await script.redo();
  expect(await texts()).toEqual(["b", "d"]);
  expect(await speaker(last)).toBe("話者なし");
  expect(tauri).not.toHaveBeenCalled();
});

const nodeOf = (panel: Panel | null, plugin: string, kind: string) =>
  panel?.plugins.find((shown) => shown.plugin === plugin)?.tree?.find((node) => node.kind === kind);

const settle = async (script: ScriptIpc, run: () => Promise<void>) => {
  const changed = new Promise<News>((resolve) => void script.open(resolve));
  await run();
  await changed;
};

test("the development Host runs a voice plugin only while it is approved", async () => {
  const id = "viiiv.voicevox";
  const script = await newScript("voice");
  const row = await script.insertRow(null, "line", "あい");
  const { act, setSlot } = script;
  const { offers } = await ipc.store();
  await manager.install(offers.find((offer) => offer.id === id)!);
  await expect(act(inspector(row), id, "speakers", 0)).rejects.toBe("capability not approved");
  const pending = (await ipc.store()).plugins.find((plugin) => plugin.id === id)!.pending;
  await manager.approve(id, pending);
  await expect(manager.setOrigin(id, "engine", "https://a")).rejects.toContain("http://");

  await settle(script, () => act(inspector(row), id, "speakers", 0));
  await settle(script, () => setSlot(inspector(row), id, "style", "1", 0));
  await setSlot(inspector(row), id, "pitch", [3, 6], 0);
  expect(nodeOf(await script.panel(inspector(row)), id, "canvas")).toMatchObject({
    values: [3, 6],
  });
  expect(nodeOf(await script.panel(inspector(row)), id, "audio")).toMatchObject({ isReady: false });
  await settle(script, () => act(inspector(row), id, "synthesize", 0));
  const audio = nodeOf(await script.panel(inspector(row)), id, "audio");
  if (audio?.kind !== "audio") throw new Error("no audio");
  expect(audio.isReady).toBe(true);
  expect((await script.artifact(id, audio.artifact)).byteLength).toBeGreaterThan(44);
  await manager.revoke(id);
  await expect(act(inspector(row), id, "speakers", 0)).rejects.toBe("capability not approved");
});

test("the development Host sets times and keeps settings of the Script", async () => {
  const script = await newScript("time");
  const row = await script.insertRow(null, "line", "あ");
  const timeline: SurfaceView = { surface: "bottom-panel", row };
  const set = (slot: string, value: string) =>
    script.setSlot(timeline, "viiiv.timeline", slot, value, 0);
  const time = async () => (await script.window(0, 1)).rows[0]?.time;
  await set(`startMs:${row}`, "1.5");
  await expect(set(`endMs:${row}`, "1")).rejects.toContain("終わり");
  await set(`endMs:${row}`, "2");
  expect(await time()).toEqual({ startMs: 1_500, endMs: 2_000 });
  await script.undo();
  expect(await time()).toEqual({ startMs: 1_500 });

  const target: SurfaceView = { surface: "export-target", row: null };
  await script.setSlot(target, "viiiv.subtitle", "skip", true, 0);
  const skip = async () => nodeOf(await script.panel(target), "viiiv.subtitle", "switch");
  expect(await skip()).toMatchObject({ value: true });
  await script.undo();
  expect(await skip()).toMatchObject({ value: false });
});

test("Scripts of the development Host are apart and stay", async () => {
  const large = scriptIpc("demo-50000");
  expect((await large.window(49_999, 100)).rows).toMatchObject([{ id: 50_000 }]);
  await large.deleteRow(1, 0);
  const sample = scriptIpc("default");
  expect((await sample.window(0, 0)).total).toBe(4);
  expect(await sample.people()).toHaveLength(1);
  expect(await large.people()).toEqual([]);
  await sample.undo();
  expect((await large.window(0, 0)).total).toBe(49_999);
  await large.undo();
  expect((await large.window(0, 0)).total).toBe(50_000);
  await expect(scriptIpc("../a").window(0, 1)).rejects.toBe("the Script does not exist");
  await expect(ipc.createScript("../a")).rejects.toContain("folder");
});

const names = async () => (await ipc.projects()).map(({ name }) => name);

test("a Project of the development Host can be made, registered and taken off", async () => {
  const before = await names();
  await ipc.createProject("New one");
  const id = await ipc.registerProject("/somewhere/kept");
  expect(await names()).toEqual([...before, "New one", "kept"]);
  await expect(ipc.registerProject("kept")).rejects.toContain("full path");
  await ipc.unregisterProject(id);
  expect(await names()).toEqual([...before, "New one"]);
});

test("inside Tauri every command goes to the Host", async () => {
  vi.stubGlobal("__TAURI_INTERNALS__", {});
  await scriptIpc("a").undo();
  expect(tauri).toHaveBeenCalledWith("undo", { script: "a" });
});

test("a production build leaves the development Host out", async () => {
  vi.stubEnv("NODE_ENV", "production");
  const result = await build({
    root: `${import.meta.dirname}/..`,
    logLevel: "silent",
    build: { write: false },
  });
  const code = [result]
    .flat()
    .flatMap((bundle) => ("output" in bundle ? bundle.output : []))
    .map((file) => ("code" in file ? file.code : ""))
    .join("");
  expect(code).toContain("open_script");
  expect(code).not.toContain("the Script does not exist");
}, 30_000);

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
  const texts = async () => (await script.window(0, 10, [])).rows.map((row) => row.text);
  const speaker = async (row: number) => {
    const panel = await panelOf(script, inspector(row));
    const node = nodeOf(panel, "viiiv.plain-speaker", "toggle-group");
    return node?.kind === "toggle-group" ? node.values : undefined;
  };
  const first = await script.insertRows(null, "line", ["a"]);
  const last = await script.insertRows(null, "line", ["c"]);
  await script.insertRows(first, "line", ["b"]);
  await script.setText(last, "d", 0);
  await script.setSlot(inspector(last), "viiiv.plain-speaker", "speaker", ["話者 A"], 0);
  expect(await speaker(last)).toEqual(["話者 A"]);
  await script.setSlot(inspector(last), "viiiv.plain-speaker", "speaker", null, 0);
  await script.deleteRows([first], 0);
  await script.flush();
  expect(await texts()).toEqual(["b", "d"]);
  expect(await script.search("d")).toEqual([{ index: 1, id: last, text: "d" }]);
  await expect(script.deleteRows([first], 0)).rejects.toBe(`row ${first} does not exist`);

  for (let step = 0; step < 7; step++) await script.undo();
  expect(await texts()).toEqual([]);
  for (let step = 0; step < 7; step++) await script.redo();
  expect(await texts()).toEqual(["b", "d"]);
  expect(await speaker(last)).toEqual([]);
  expect(tauri).not.toHaveBeenCalled();
});

const panelOf = async (script: ScriptIpc, view: SurfaceView) => (await script.panels([view]))[0]!;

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
  const row = await script.insertRows(null, "line", ["あい"]);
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
  expect(nodeOf(await panelOf(script, inspector(row)), id, "canvas")).toMatchObject({
    values: [3, 6],
  });
  expect(nodeOf(await panelOf(script, inspector(row)), id, "audio")).toMatchObject({
    isReady: false,
  });
  await settle(script, () => act(inspector(row), id, "synthesize", 0));
  const audio = nodeOf(await panelOf(script, inspector(row)), id, "audio");
  if (audio?.kind !== "audio") throw new Error("no audio");
  expect(audio.isReady).toBe(true);
  expect((await script.artifact(id, audio.artifact)).byteLength).toBeGreaterThan(44);
  await manager.revoke(id);
  await expect(act(inspector(row), id, "speakers", 0)).rejects.toBe("capability not approved");
});

test("the development Host sets times and keeps settings of the Script", async () => {
  const script = await newScript("time");
  const row = await script.insertRows(null, "line", ["あ"]);
  const timeline: SurfaceView = { surface: "bottom-panel", row };
  const set = (slot: string, value: string) =>
    script.setSlot(timeline, "viiiv.timeline", slot, value, 0);
  const time = async () => (await script.window(0, 1, [])).rows[0]?.time;
  await set(`startMs:${row}`, "1.5");
  await expect(set(`endMs:${row}`, "1")).rejects.toContain("終わり");
  await set(`endMs:${row}`, "2");
  expect(await time()).toEqual({ startMs: 1_500, endMs: 2_000 });
  await script.undo();
  expect(await time()).toEqual({ startMs: 1_500 });

  const target: SurfaceView = { surface: "export-target", row: null };
  await script.setSlot(target, "viiiv.subtitle", "skip", true, 0);
  const skip = async () => nodeOf(await panelOf(script, target), "viiiv.subtitle", "switch");
  expect(await skip()).toMatchObject({ value: true });
  await script.undo();
  expect(await skip()).toMatchObject({ value: false });
});

test("the development Host changes many rows at once and undoes them together", async () => {
  const script = await newScript("many");
  const texts = async () => (await script.window(0, 10, [])).rows.map((row) => row.text);
  await script.insertRows(null, "section", ["one"]);
  const last = await script.insertRows(null, "line", ["one", "two", "one one"]);
  expect(await script.outline()).toMatchObject([{ index: 0, text: "one" }]);
  expect(await script.replaceText("one", "1", 0)).toBe(3);
  expect(await texts()).toEqual(["1", "1", "two", "1 1"]);
  await script.undo();
  expect(await texts()).toEqual(["one", "one", "two", "one one"]);
  await script.deleteRows([last - 2, last], 0);
  expect(await texts()).toEqual(["one", "two"]);
  await script.undo();
  expect(await texts()).toEqual(["one", "one", "two", "one one"]);
});

test("a template of the development Host brings the speakers of another Script", async () => {
  const [from, to] = [await newScript("from"), await newScript("to")];
  const page: SurfaceView = { surface: "settings-page", row: null };
  const picker: SurfaceView = { surface: "speaker-picker", row: null };
  const { plugins } = await ipc.store();
  const id = "viiiv.templates";
  await from.act(picker, "viiiv.plain-speaker", "add", 0);
  await from.setSlot(page, id, "save", "five", 0);
  await expect(to.act(page, id, "apply:five", 0)).rejects.toBe("capability not approved");
  await manager.approve(id, plugins.find((plugin) => plugin.id === id)!.pending);
  await to.act(page, id, "apply:five", 0);
  const { tree } = (await panelOf(to, picker))!.plugins[0]!;
  expect(tree?.filter((node) => node.kind === "text-field")).toHaveLength(5);
});

test("Scripts of the development Host are apart and stay", async () => {
  const large = scriptIpc("demo-50000");
  expect((await large.window(49_999, 100, [])).rows).toMatchObject([{ id: 50_000 }]);
  await large.deleteRows([1], 0);
  const sample = scriptIpc("default");
  expect((await sample.window(0, 0, [])).total).toBe(4);
  expect(await sample.people()).toHaveLength(1);
  expect(await large.people()).toEqual([]);
  await sample.undo();
  expect((await large.window(0, 0, [])).total).toBe(49_999);
  await large.undo();
  expect((await large.window(0, 0, [])).total).toBe(50_000);
  await expect(scriptIpc("../a").window(0, 1, [])).rejects.toBe("the Script does not exist");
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

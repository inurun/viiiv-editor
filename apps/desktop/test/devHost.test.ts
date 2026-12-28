import type { Panel } from "@viiiv/client";
import { afterEach, expect, test, vi } from "vitest";
import { build } from "vite";

import { ipc, manager } from "../src/ipc";

const tauri = vi.hoisted(() => vi.fn(async () => {}));
vi.mock("@tauri-apps/api/core", () => ({ invoke: tauri, Channel: vi.fn() }));

afterEach(() => {
  vi.unstubAllGlobals();
  vi.unstubAllEnvs();
});

const texts = async () => (await ipc.window(0, 10)).rows.map((row) => row.text);

test("the development Host edits, searches, undoes and redoes outside Tauri", async () => {
  await ipc.openScript("test");
  const first = await ipc.insertRow(null, "line", "a");
  const last = await ipc.insertRow(null, "line", "c");
  await ipc.insertRow(first, "line", "b");
  const writer = ipc.writer();
  await writer.setText(last, "d", 0);
  await writer.act(last, "viiiv.plain-speaker", "話者 A", 0);
  expect(await speaker(last)).toBe("話者 A");
  await writer.act(last, "viiiv.plain-speaker", "clear", 0);
  await ipc.deleteRow(first, 0);
  await ipc.flush();
  expect(await texts()).toEqual(["b", "d"]);
  expect(await ipc.search("d")).toEqual([{ index: 1, id: last, text: "d" }]);
  await expect(ipc.deleteRow(first, 0)).rejects.toBe(`row ${first} does not exist`);

  for (let step = 0; step < 7; step++) await ipc.undo();
  expect(await texts()).toEqual([]);
  for (let step = 0; step < 7; step++) await ipc.redo();
  expect(await texts()).toEqual(["b", "d"]);
  expect(await speaker(last)).toBe("話者なし");
  expect(tauri).not.toHaveBeenCalled();
});

const nodeOf = (panel: Panel | null, plugin: string, kind: string) =>
  panel?.plugins.find((shown) => shown.plugin === plugin)?.tree?.find((node) => node.kind === kind);

async function speaker(row: number) {
  const node = nodeOf(await ipc.panel(row), "viiiv.plain-speaker", "text");
  return node?.kind === "text" ? node.text : undefined;
}

const settle = async (run: () => Promise<void>) => {
  const changed = new Promise<void>((resolve) => void ipc.watch(resolve));
  await run();
  await changed;
};

test("the development Host runs a voice plugin only while it is approved", async () => {
  const id = "viiiv.voicevox";
  await ipc.openScript("voice");
  const row = await ipc.insertRow(null, "line", "あい");
  const { act, setSlot } = ipc.writer();
  const { offers } = await ipc.store();
  await manager.install(offers.find((offer) => offer.id === id)!);
  await expect(act(row, id, "speakers", 0)).rejects.toBe("capability not approved");
  const pending = (await ipc.store()).plugins.find((plugin) => plugin.id === id)!.pending;
  await manager.approve(id, pending);
  await expect(manager.setOrigin(id, "engine", "https://a")).rejects.toContain("http://");

  await settle(() => act(row, id, "speakers", 0));
  await settle(() => setSlot(row, id, "style", "1", 0));
  await setSlot(row, id, "pitch", [3, 6], 0);
  expect(nodeOf(await ipc.panel(row), id, "canvas")).toMatchObject({ values: [3, 6] });
  expect(nodeOf(await ipc.panel(row), id, "audio")).toMatchObject({ isReady: false });
  await settle(() => act(row, id, "synthesize", 0));
  const audio = nodeOf(await ipc.panel(row), id, "audio");
  if (audio?.kind !== "audio") throw new Error("no audio");
  expect(audio.isReady).toBe(true);
  expect((await ipc.artifact(id, audio.artifact)).byteLength).toBeGreaterThan(44);
  await manager.revoke(id);
  await expect(act(row, id, "speakers", 0)).rejects.toBe("capability not approved");
});

test("demo:N opens N rows and reopening keeps them but drops the history", async () => {
  await ipc.openScript("demo:50000");
  expect((await ipc.window(49_999, 100)).rows).toMatchObject([{ id: 50_000 }]);
  await ipc.deleteRow(1, 0);
  await ipc.openScript("");
  await ipc.openScript("demo:50000");
  await ipc.undo();
  expect((await ipc.window(0, 0)).total).toBe(49_999);
  await ipc.redo();
  expect((await ipc.window(0, 0)).total).toBe(49_999);
});

test("inside Tauri every command goes to the Host", async () => {
  vi.stubGlobal("__TAURI_INTERNALS__", {});
  await ipc.undo();
  expect(tauri).toHaveBeenCalledWith("undo", undefined);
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
  expect(code).not.toContain("no script is open");
}, 30_000);

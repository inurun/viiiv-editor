import { afterEach, expect, test, vi } from "vitest";
import { build } from "vite";

import { ipc } from "../src/ipc";

const tauri = vi.hoisted(() => vi.fn(async () => {}));
vi.mock("@tauri-apps/api/core", () => ({ invoke: tauri }));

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
  await writer.setText(last, "d");
  await writer.setExt(last, "speed", 1.5);
  expect((await ipc.row(last))?.speed).toBe(1.5);
  await writer.unsetExt(last, "speed");
  await ipc.deleteRow(first);
  await ipc.flush();
  expect(await texts()).toEqual(["b", "d"]);
  expect(await ipc.search("d")).toEqual([{ index: 1, id: last, text: "d" }]);
  await expect(ipc.deleteRow(first)).rejects.toBe(`row ${first} does not exist`);

  for (let step = 0; step < 7; step++) await ipc.undo();
  expect(await texts()).toEqual([]);
  for (let step = 0; step < 7; step++) await ipc.redo();
  expect(await texts()).toEqual(["b", "d"]);
  expect((await ipc.row(last))?.speed).toBe(null);
  expect(tauri).not.toHaveBeenCalled();
});

test("demo:N opens N rows and reopening keeps them but drops the history", async () => {
  await ipc.openScript("demo:50000");
  expect((await ipc.window(49_999, 100)).rows).toMatchObject([{ id: 50_000 }]);
  await ipc.deleteRow(1);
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

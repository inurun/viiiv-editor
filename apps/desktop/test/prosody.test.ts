import { englishOf, type Text } from "@viiiv/i18n";
import { beforeAll, expect, test, vi } from "vitest";

import { invoke } from "../src/devHost";

const VOICEVOX = "viiiv.voicevox";
const PROSODY = "viiiv.cloud-prosody";
const script = "default";

type Plugin = { id: string; pending: unknown[] };
type Voices = { missing: number; making: unknown };
type Panel = { plugins: { plugin: string; tree: { text?: Text }[] }[] };

const missing = async () => ((await invoke("voices", { script })) as Voices).missing;
const act = (surface: string, row: number | null, action: string) =>
  invoke("plugin_action", { script, view: { surface, row }, plugin: PROSODY, action });

async function texts(plugin: string, row: number) {
  const views = [{ surface: "inspector", row }];
  const [panel] = (await invoke("panels", { script, views })) as [Panel];
  const { tree } = panel.plugins.find((it) => it.plugin === plugin)!;
  return tree.map(({ text }) => text && englishOf(text)).join("\n");
}

async function makeAll() {
  await invoke("update_voices", { script });
  await vi.waitFor(async () => {
    expect(((await invoke("voices", { script })) as Voices).making).toBeNull();
    expect(await missing()).toBe(0);
  }, 3_000);
}

beforeAll(async () => {
  for (const plugin of [VOICEVOX, PROSODY]) {
    await invoke("install_plugin", { plugin, sha256: `${plugin}@0.1.0` });
    const { plugins } = (await invoke("store")) as { plugins: Plugin[] };
    const { pending } = plugins.find(({ id }) => id === plugin)!;
    await invoke("approve_plugin", { plugin, shown: pending });
  }
  const view = { surface: "speaker-picker", row: null };
  const value = [JSON.stringify({ id: "a", name: "A", voices: { [VOICEVOX]: "1" } })];
  const plugin = "viiiv.plain-speaker";
  await invoke("plugin_slot", { script, view, plugin, slot: "add", value });
  const slot = { surface: "line-form", plugin, slot: "speaker", rows: [2, 3, 4], value: ["a"] };
  await invoke("plugin_slots", { script, ...slot });
  await makeAll();
});

test("voices are missing after an extraction, and turning it off brings the old ones back", async () => {
  await invoke("set_text", { script, id: 4, text: "???" });
  await makeAll();
  await act("review-panel", null, "extract-all");
  await vi.waitFor(async () => expect(await missing()).toBe(2), 3_000);
  expect(await texts(PROSODY, 2)).toContain("up to date");
  expect(await texts(PROSODY, 4)).toContain("can’t read this line");
  expect(await texts(VOICEVOX, 2)).toContain("not in the voice yet");
  await makeAll();
  expect(await texts(VOICEVOX, 2)).toContain("Speaks with the prosody");

  const view = { surface: "settings-page", row: null };
  const setting = { script, view, plugin: VOICEVOX, slot: "use-prosody" };
  await invoke("plugin_slot", { ...setting, value: false });
  expect(await texts(VOICEVOX, 2)).toContain("turned off in the script settings");
  expect(await missing()).toBe(2);
  await invoke("plugin_slot", { ...setting, value: true });
  expect(await missing()).toBe(0);
  expect(await texts(VOICEVOX, 2)).toContain("Speaks with the prosody");

  await act("inspector", 2, "clear");
  expect(await missing()).toBe(1);
  await invoke("set_text", { script, id: 3, text: "Another text" });
  expect(await texts(PROSODY, 3)).toContain("The text has changed");
});

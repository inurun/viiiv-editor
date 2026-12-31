import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, before, describe, test } from "node:test";

import { pluginSlot, type SurfaceView } from "@viiiv/client";
import { englishOf, textOf } from "@viiiv/i18n";

import { startRelay } from "../relay.ts";
import { startCatalog, startEngine, startHost, until, type Grant, type Host } from "./host.ts";
import { createWire, startPhone, type Wire } from "./phone.ts";

const ROUND_TRIP_MS = 200;
const VOICEVOX = "viiiv.voicevox";
const inspector = (row: number): SurfaceView => ({ surface: "inspector", row });

let relay: Awaited<ReturnType<typeof startRelay>>;
before(async () => {
  relay = await startRelay();
});
after(() => relay.close());

type Phone = ReturnType<typeof startPhone>;

async function withHost(
  rows: number,
  run: (
    host: Host,
    start: (wire?: Wire, grant?: Grant, name?: string) => Promise<Phone>,
  ) => Promise<void>,
  env?: NodeJS.ProcessEnv,
) {
  const host = await startHost(relay.url, rows, env);
  const phones: Phone[] = [];
  try {
    await run(host, async (wire, grant, name) => {
      const phone = startPhone(await host.offer(grant), wire, name);
      phones.push(phone);
      await phone.ready();
      return phone;
    });
  } finally {
    phones.forEach((phone) => phone.host.stop());
    await host.close();
  }
}

async function measure(run: () => void, isDone: () => boolean) {
  const from = performance.now();
  run();
  await until(isDone);
  return performance.now() - from;
}

const seconds = (ms: number) => `${(ms / 1000).toFixed(2)} s`;
const refused = (phone: Phone) => until(() => phone.host.state.get() === "refused");

const fails = (action: Promise<unknown>, reason: RegExp) =>
  action.then(
    () => assert.fail("done"),
    (error) => assert.match(englishOf(textOf(error)), reason),
  );

const DEFAULT = { projectId: "default", scriptId: "default" };

// Another project with a script of its own, which has one row.
async function addProject(host: Host) {
  const projectId = await host.run<string>("project shared");
  await host.run(`script ${projectId} 第2話`);
  const at = { projectId, scriptId: "第2話" };
  await host.run(`open ${projectId} 第2話`);
  await host.run("insert only here");
  return at;
}

describe("one Host", { concurrency: false }, () => {
  test("a phone edits, undoes and redoes, and the Relay reads nothing", () =>
    withHost(3, async (host, start) => {
      const phone = await start();
      const { rows, selection, undo, redo, insert, remove, select, waiting } = phone.workspace();
      assert.deepEqual(rows.view(), { start: 0, total: 3, ids: [1, 2, 3] });
      const settle = () => until(() => waiting.get() === 0);
      const texts = async () => (await host.rows(0, 10)).rows.map((row) => row.text);
      const [, second, third] = await texts();

      assert.equal(await phone.edit(1, "秘密の台詞 secret"), undefined);
      assert.equal(phone.text(1), "秘密の台詞 secret");
      void insert(1, "line", [""]);
      await settle();
      assert.deepEqual(await texts(), ["秘密の台詞 secret", "", second, third]);
      remove([2]);
      await settle();
      assert.deepEqual(rows.view().ids, [1, 4, 3]);
      undo();
      undo();
      undo();
      await settle();
      assert.deepEqual(await texts(), ["これは1行目の台詞です。", second, third]);
      redo();
      await settle();
      assert.equal(phone.text(1), "秘密の台詞 secret");

      await host.run("text 3 PC で変えた secret");
      await until(() => phone.text(3) === "PC で変えた secret");
      select(2);
      await until(() => phone.panel()?.row?.id === 2);
      remove([2]);
      await until(() => selection.get() === null);

      const { frames } = phone.wire;
      assert.ok(frames.length > 20);
      for (const { bytes } of frames) {
        const seen = Buffer.from(bytes);
        for (const text of ["秘密", "台詞", "secret", "setText", "rows", "e2e phone"]) {
          assert.equal(seen.indexOf(text), -1);
        }
      }
    }));

  test("a plugin makes a sound that arrives whole", async () => {
    const engine = await startEngine();
    try {
      await withHost(1, async (host, start) => {
        await host.run(`voicevox ${engine.origin}`);
        const phone = await start();
        const { act, select, slots, artifact } = phone.workspace();
        const node = (kind: string) => phone.node(VOICEVOX, kind);
        select(1);
        await until(() => node("button") !== undefined);
        act(inspector(1), VOICEVOX, "speakers");
        await until(() => node("select") !== undefined);
        const choice = node("select");
        assert.equal(choice?.kind === "select" && choice.options.length, 60);

        const set = async (slot: string, value: string | number[]) => {
          const key = pluginSlot(inspector(1), VOICEVOX, slot);
          slots.input(key, value);
          await slots.commit(key);
          assert.equal(slots.get(key), undefined);
        };
        await set("style", "7");
        await until(() => node("canvas") !== undefined);
        await set("pitch", [6, 5.5]);
        const canvas = node("canvas");
        assert.deepEqual(canvas?.kind === "canvas" && canvas.values, [6, 5.5]);

        act(inspector(1), VOICEVOX, "synthesize");
        const audio = () => {
          const found = node("audio");
          return found?.kind === "audio" ? found : undefined;
        };
        await until(() => audio()?.isReady === true);
        const sound = await artifact(VOICEVOX, audio()!.artifact);
        assert.ok(Buffer.from(sound).equals(engine.sound));
        await assert.rejects(async () => {
          await artifact(VOICEVOX, "../script.jsonl").catch((reason) => {
            throw new Error(englishOf(textOf(reason)));
          });
        });
        assert.equal(
          phone.panel()?.plugins.every((shown) => shown.error === null),
          true,
        );
      });
    } finally {
      engine.close();
    }
  });

  test("more than the Host takes at once is refused, and the connection stays", () =>
    withHost(1, async (host, start) => {
      const phone = await start();
      const { insert, error, waiting } = phone.workspace();
      const states: string[] = [];
      phone.host.state.subscribe(() => states.push(phone.host.state.get()));
      assert.equal(await insert(1, "line", ["あ".repeat(350_000)]), null);
      assert.match(englishOf(error.get()), /smaller parts/);
      assert.equal(waiting.get(), 0);
      // Close to the limit.
      assert.equal(await insert(1, "line", ["a".repeat(1_044_000), "b"]), 3);
      assert.equal(await phone.edit(1, "after"), undefined);
      assert.equal((await host.rows(0, 9)).rows[0]!.text, "after");
      assert.deepEqual(states, []);
    }));

  test("a phone sets a time on the timeline and imports lines", () =>
    withHost(3, async (_host, start) => {
      const phone = await start();
      const { rows, slots, act, panels } = phone.workspace();
      const set = async (view: SurfaceView, plugin: string, slot: string, value: string) => {
        const key = pluginSlot(view, plugin, slot);
        slots.input(key, value);
        await slots.commit(key);
        return slots.get(key);
      };
      // Both are on the screen at once, next to the panel of the row.
      const timeline: SurfaceView = { surface: "bottom-panel", row: null };
      const target: SurfaceView = { surface: "export-target", row: null };
      for (const { surface } of [timeline, target]) panels.subscribe({ surface }, () => {});
      const isThere = ({ surface }: SurfaceView) => panels.get({ surface }) !== null;
      await until(() => isThere(timeline) && isThere(target));
      assert.equal(await set(timeline, "viiiv.timeline", "end:2", "0:01.5"), undefined);
      assert.deepEqual(rows.get(2)?.time, { endMs: 1_500 });
      const late = await set(timeline, "viiiv.timeline", "start:2", "0:02");
      assert.equal(late?.state, "rejected");

      slots.input("startMs:3", "1.5");
      await slots.commit("startMs:3");
      assert.deepEqual(rows.get(3)?.time, { startMs: 1_500 });
      assert.equal(await set(timeline, "viiiv.timeline", "end:3", "0:01.6"), undefined);
      assert.deepEqual(rows.get(3)?.time, { startMs: 1_500, endMs: 1_600 });

      const srt = "1\n00:00:03,000 --> 00:00:04,000\n取り込んだ行\n";
      assert.equal(await set(target, "viiiv.subtitle", "paste", srt), undefined);
      act(target, "viiiv.subtitle", "import");
      await until(() => rows.view().total === 4);
      const last = rows.get(rows.view().ids[3]!);
      assert.equal(last?.text, "取り込んだ行");
      assert.deepEqual(last?.time, { startMs: 3_000, endMs: 4_000 });
    }));

  test("a phone plays the lines one after the other and finds the sections", () =>
    withHost(3, async (_, start) => {
      const phone = await start();
      const { slots, playback, insert, outline, texts, voices, watchVoices } = phone.workspace();
      const release = watchVoices();
      await until(() => voices.get() !== null);
      for (const [id, startMs, endMs] of [
        [1, "0:00", "0:00.1"],
        [3, "0:00.2", "0:00.3"],
      ] as const) {
        slots.input(`startMs:${id}`, startMs);
        slots.input(`endMs:${id}`, endMs);
        await slots.commit(`startMs:${id}`);
        await slots.commit(`endMs:${id}`);
      }
      await until(() => voices.get()?.lengthMs === 300);
      const heard: (number | null)[] = [];
      playback.current.subscribe(() => heard.push(playback.current.get()));
      playback.play();
      await until(() => !playback.isPlaying.get() && playback.position.get() === 300);
      assert.deepEqual(heard, [1, 3, null]);
      playback.playFrom(3);
      await until(() => playback.current.get() === 3);
      playback.stop();
      assert.equal(playback.position.get(), 0);

      await insert(1, "section", ["第二章"]);
      const [section] = await outline();
      assert.deepEqual([section?.index, section?.text], [1, "第二章"]);
      assert.equal((await texts([1, section!.id]))?.length, 2);
      release();
    }));

  test("an owner organizes a Project and sees its files, and a guest does not", () =>
    withHost(1, async (host, start) => {
      const dir = await mkdtemp(join(tmpdir(), "viiiv-project-"));
      const projectId = await host.run<string>(`register ${dir}`);
      const scriptId = "第2話";
      await host.run(`script ${projectId} ${scriptId}`);
      await host.run(`open ${projectId} ${scriptId}`);
      await host.run("insert only here");
      const shared: Grant = { role: "guest", scope: { type: "projects", ids: [projectId] } };
      const [phone, guest] = [await start(), startPhone(await host.offer(shared))];
      await until(() => guest.host.access.get() !== null);
      try {
        await mkdir(join(dir, "assets"));
        const sound = Buffer.alloc(120_000, "RIFF rain ");
        await writeFile(join(dir, "assets/Rain.wav"), sound);

        const listed = await phone.host.assets(projectId);
        assert.deepEqual(
          listed.files.map((file) => file.path),
          ["assets/Rain.wav"],
        );
        const loaded = await phone.host.asset(projectId, "assets/Rain.wav");
        assert.ok(Buffer.from(loaded).equals(sound));
        await fails(phone.host.asset(projectId, "../remote.json"), /./);

        const views = await guest.host.describeScripts(projectId, "only");
        assert.equal(views.find(({ id }) => id === scriptId)?.found, "only here");
        const key = { projectId, scriptId };
        await fails(guest.host.assets(projectId), /not allowed/);
        await fails(guest.host.renameScript(key, "mine"), /not allowed/);
        await fails(guest.host.renameProject(projectId, "mine"), /not allowed/);
        await fails(guest.host.deleteScript(key), /not allowed/);
        await fails(guest.host.describeScripts("default", ""), /does not exist/);

        await phone.go(key);
        await phone.host.renameScript(key, "第3話");
        await until(() => phone.host.workspace.get()?.at.scriptId === "第3話");
        await phone.host.renameProject(projectId, "新しい名前");
        const project = () => phone.host.access.get()?.projects.find(({ id }) => id === projectId);
        await until(() => project()?.name === "新しい名前");
        await phone.host.deleteScript({ projectId, scriptId: "第3話" });
        await until(() => phone.host.workspace.get() === null);
        await until(() => project()?.scripts.join() === "default");
      } finally {
        guest.host.stop();
        await rm(dir, { recursive: true });
      }
    }));

  test("a phone installs, approves, updates and removes a plugin", async () => {
    const id = "com.example.hostile";
    const catalog = await startCatalog();
    const manage = async (host: Host, start: () => Promise<Phone>) => {
      const phone = await start();
      const watcher = await start();
      const { manager, store } = phone.host;
      const plugin = () => store.get()?.plugins.find((found) => found.id === id);
      const offer = () => store.get()?.offers.find((found) => found.id === id);
      await until(() => store.get() !== null);
      assert.equal(store.get()!.catalog.state, "unread");
      assert.equal(store.get()!.app.state, "unconfigured");
      await manager.refresh();
      await until(() => store.get()!.catalog.state === "failed");

      await catalog.release("verified", "0.1.0");
      catalog.unsign();
      await manager.refresh();
      const { catalog: unsigned } = store.get()!;
      assert.match(JSON.stringify(unsigned), /no valid signature/);
      assert.equal(offer(), undefined);

      await catalog.release("verified", "0.1.0");
      await manager.refresh();
      await until(() => offer() !== undefined);
      const first = offer()!;
      await manager.install(first);
      await until(() => plugin()?.pending.length === 3);
      assert.deepEqual(plugin()!.approved, []);
      await manager.approve(id, [{ "read-ext": "other" }]);
      assert.equal(plugin()!.pending.length, 3);
      await manager.approve(id, plugin()!.pending);
      await until(() => plugin()!.pending.length === 0);

      const { select, slots } = phone.workspace();
      select(1);
      await until(() => phone.node(id, "slider") !== undefined);
      slots.input(pluginSlot(inspector(1), id, "slider"), 0.25);
      await slots.commit(pluginSlot(inspector(1), id, "slider"));
      const isKept = async () => (await host.persisted()).includes("[1,2]");
      await until(isKept);

      await catalog.release("verified-v2", "0.2.0");
      await manager.refresh();
      await until(() => plugin()?.update?.version === "0.2.0");
      const update = plugin()!.update!;
      await fails(manager.install(first), /./);
      catalog.break("0.2.0");
      await fails(manager.install(update), /SHA-256/);
      assert.equal(plugin()!.version, "0.1.0");
      await catalog.release("verified-v2", "0.2.0");
      await manager.install(update);
      await until(() => plugin()?.version === "0.2.0");
      assert.deepEqual(plugin()!.pending, [{ "read-ext": "speed" }]);
      await manager.approve(id, plugin()!.pending);

      await manager.enable(id, false);
      await until(() => plugin()!.isEnabled === false && plugin()!.approved.length === 4);
      const seen = () => watcher.host.store.get()?.plugins.find((found) => found.id === id);
      await until(() => seen()?.isEnabled === false);
      await manager.remove(id);
      await until(() => plugin() === undefined);
      assert.ok(await isKept());

      await fails(manager.sideload("http://example.com/plugin.wasm"), /https/);
      await fails(manager.sideload(await catalog.release("verified", "0.1.0")), /claims Verified/);
      await manager.sideload(await catalog.release("none", "0.1.0"));
      await until(() => plugin()?.isSideloaded === true);
      assert.equal(plugin()!.tier, "third-party");
      assert.equal(plugin()!.pending.length, 3);
      await fails(manager.remove("viiiv.plain-speaker"), /./);

      phone.wire.isDown = true;
      const lost = fails(manager.remove(id), /The connection was lost/);
      phone.wire.cut();
      await lost;
      await fails(manager.remove(id), /Not connected/);
    };
    try {
      await withHost(2, manage, catalog.env);
    } finally {
      catalog.close();
    }
  });

  test("a phone that is revoked during a download installs nothing", async () => {
    const catalog = await startCatalog();
    const manage = async (host: Host, start: () => Promise<Phone>) => {
      const phone = await start();
      const { manager, store } = phone.host;
      await catalog.release("verified", "0.1.0");
      await manager.refresh();
      const offer = () => store.get()?.offers.find(({ tier }) => tier === "verified");
      await until(() => offer() !== undefined);
      const { isAsked, release } = catalog.hold();
      const installing = fails(manager.install(offer()!), /./);
      await isAsked;
      await host.run("revoke");
      release();
      await installing;
      const other = await start();
      // The next install waits for the first to end.
      await until(
        () => other.host.store.get()?.offers.some(({ tier }) => tier === "official") === true,
      );
      const { offers } = other.host.store.get()!;
      await other.host.manager.install(offers.find(({ tier }) => tier === "official")!);
      await until(() => other.host.store.get()!.plugins.some(({ tier }) => tier === "official"));
      const { plugins } = other.host.store.get()!;
      const added = plugins.filter(({ tier }) => tier !== "built-in").map(({ id }) => id);
      assert.deepEqual(added, [VOICEVOX]);
    };
    try {
      await withHost(1, manage, catalog.env);
    } finally {
      catalog.close();
    }
  });

  test("two devices work apart, and together on one Script with its sound", async () => {
    const engine = await startEngine();
    try {
      await withHost(3, async (host, start) => {
        await host.run(`voicevox ${engine.origin}`);
        const other = await addProject(host);
        const owner = await start(createWire(), undefined, "owner");
        const scope = { type: "projects" as const, ids: ["default", other.projectId] };
        const guest = await start(createWire(), { role: "guest", scope }, "guest");
        assert.deepEqual(owner.workspace().at, DEFAULT);
        assert.deepEqual(
          guest.host.access.get()!.projects.map(({ name, scripts }) => [name, scripts]),
          [
            [{ en: "Default Project", ja: "最初のプロジェクト" }, ["default"]],
            ["shared", ["default", "第2話"]],
          ],
        );

        await guest.go(other);
        assert.equal(guest.text(1), "only here");
        const edits = [owner.edit(1, "by the owner"), guest.edit(1, "by the guest")];
        assert.deepEqual(await Promise.all(edits), [undefined, undefined]);
        assert.equal(owner.text(1), "by the owner");
        assert.equal(guest.text(1), "by the guest");
        assert.deepEqual(owner.workspace().people.all(), []);

        await guest.go(DEFAULT);
        assert.equal(guest.text(1), "by the owner");
        guest.workspace().select(1);
        const seen = () =>
          owner
            .workspace()
            .people.get(1)
            ?.map(({ name, role }) => [name, role]);
        await until(() => seen() !== undefined);
        assert.deepEqual(seen(), [["guest", "guest"]]);
        owner.workspace().select(1);
        await until(() => guest.workspace().people.get(1)?.[0]?.name === "owner");
        assert.equal(await guest.edit(2, "together"), undefined);
        await until(() => owner.text(2) === "together");

        await until(() => owner.node(VOICEVOX, "button") !== undefined);
        owner.workspace().act(inspector(1), VOICEVOX, "speakers");
        // What the plugin found out for one of them is there for the other.
        await until(() => guest.node(VOICEVOX, "select") !== undefined);
        const key = pluginSlot(inspector(1), VOICEVOX, "style");
        guest.workspace().slots.input(key, "7");
        await guest.workspace().slots.commit(key);
        await until(() => owner.node(VOICEVOX, "audio") !== undefined);
        guest.workspace().act(inspector(1), VOICEVOX, "synthesize");
        const sound = (phone: Phone) => {
          const audio = phone.node(VOICEVOX, "audio");
          return audio?.kind === "audio" && audio.isReady ? audio.artifact : undefined;
        };
        await until(() => sound(owner) !== undefined && sound(guest) !== undefined);
        assert.equal(sound(owner), sound(guest));
        const heard = [owner, guest].map((phone) =>
          phone.workspace().artifact(VOICEVOX, sound(phone)!),
        );
        for (const bytes of await Promise.all(heard)) {
          assert.ok(Buffer.from(bytes).equals(engine.sound));
        }

        guest.host.stop();
        await until(() => owner.workspace().people.all().length === 0);
      });
    } finally {
      engine.close();
    }
  });

  test("a guest gets only what is shared, until that ends", () =>
    withHost(2, async (host, start) => {
      const other = await addProject(host);
      const grant: Grant = { role: "guest", scope: { type: "scripts", ids: [other] } };
      const guest = await start(undefined, grant);
      const { access, notice, workspace, manager, store } = guest.host;
      assert.deepEqual(guest.workspace().at, other);
      assert.deepEqual(access.get(), {
        role: "guest",
        canCreateProjects: false,
        projects: [
          {
            id: other.projectId,
            name: "shared",
            canCreateScripts: false,
            canOrganize: false,
            isMissing: false,
            scripts: ["第2話"],
          },
        ],
      });
      await fails(manager.enable("viiiv.plain-speaker", false), /not allowed/);
      await fails(guest.host.createScript(other.projectId, "new"), /not allowed/);
      await fails(guest.host.createProject("new"), /not allowed/);
      assert.equal(store.get(), null);
      guest.host.open(DEFAULT);
      await until(() => workspace.get() === null);
      assert.match(englishOf(notice.get()), /default/);

      await guest.go(other);
      const wider: Grant = { role: "owner", scope: { type: "projects", ids: [other.projectId] } };
      await host.run(`grant 0 ${JSON.stringify(wider)}`);
      await until(() => store.get() !== null);
      await guest.host.createScript(other.projectId, "第3話");
      assert.equal(guest.workspace().at.scriptId, "第3話");
      await guest.host.createProject("made far away");
      const made = guest.workspace().at.projectId;
      await until(() => access.get()!.projects.some(({ id }) => id === made));

      await host.run(`grant 0 ${JSON.stringify(grant)}`);
      await until(() => workspace.get() === null && store.get() === null);
      assert.equal(guest.host.state.get(), "online");
      await guest.go(other);
      await host.run("revoke");
      await refused(guest);
    }));

  test("a changed or repeated frame ends the connection and changes nothing", () =>
    withHost(2, async (host, start) => {
      const phone = await start();
      const { wire, workspace } = phone;
      let changes = 0;
      wire.change = ({ isSent, bytes }) => {
        if (!isSent || changes > 0) return [bytes];
        changes++;
        const changed = bytes.slice();
        changed[Math.floor(changed.length / 2)]! ^= 1;
        return [changed];
      };
      // The edit arrives after a new connection, although its first frame was destroyed.
      assert.equal(await phone.edit(1, "changed on the way"), undefined);
      assert.equal(changes, 1);

      wire.change = ({ isSent, bytes }) => (isSent ? [bytes, bytes] : [bytes]);
      workspace().insert(null, "line", [""]);
      await until(async () => (await host.rows(0, 9)).total === 3);
      wire.change = ({ bytes }) => [bytes];
      await until(() => workspace().waiting.get() === 0);
      const old = wire.frames.filter(({ isSent }) => isSent).map(({ bytes }) => bytes);
      for (const bytes of old) wire.replay(bytes);
      assert.equal(await phone.edit(2, "last"), undefined);
      const texts = (await host.rows(0, 9)).rows.map((row) => row.text);
      assert.deepEqual(texts, ["changed on the way", "last", ""]);
    }));

  test("wrong keys, used codes and revoked phones are refused", () =>
    withHost(1, async (host, start) => {
      const phone = await start();
      const pairing = phone.pairing();
      assert.equal(pairing.secret, null);
      const code = await host.offer();
      const used = startPhone(code);
      await used.ready();
      const other = "A".repeat(43);
      const strangers = [
        startPhone(code),
        startPhone({ ...pairing, hostKey: used.pairing().deviceKey }),
        startPhone({ ...pairing, deviceKey: other }),
        startPhone({ ...pairing, deviceKey: "C".repeat(43), secret: other }),
      ];
      await Promise.all(strangers.map(refused));

      const { devices } = await host.view();
      assert.deepEqual(
        devices.map(({ name, isConnected }) => [name, isConnected]),
        [
          ["e2e phone", true],
          ["e2e phone", true],
        ],
      );
      await host.run("revoke");
      await Promise.all([phone, used].map(refused));
      assert.deepEqual((await host.view()).devices, []);
      [used, ...strangers].forEach((stranger) => stranger.host.stop());
    }));

  test("a selection during a scroll does not end the connection", () =>
    withHost(1_000, async (_host, start) => {
      const phone = await start(createWire(ROUND_TRIP_MS));
      const { rows, select, show } = phone.workspace();
      const states: string[] = [];
      phone.host.state.subscribe(() => states.push(phone.host.state.get()));
      select(10);
      await until(() => phone.panel()?.row?.id === 10);
      // The Host still counts row 10 as shown when it answers the first of these.
      show(500, 100);
      show(0, 100);
      select(20);
      await until(() => rows.view().start === 0 && phone.panel()?.row?.id === 20);
      assert.deepEqual(
        rows.view().ids.slice(0, 20),
        Array.from({ length: 20 }, (_, at) => at + 1),
      );
      assert.equal(phone.text(10), "これは10行目の台詞です。");
      assert.deepEqual(states, []);
    }));

  test("a phone that missed the end of the pairing gets in after the code is gone", () =>
    withHost(1, async (host) => {
      const wire = createWire();
      let replies = 0;
      // Only the reply to the greeting arrives.
      wire.change = ({ isSent, bytes }) => (isSent || replies++ === 0 ? [bytes] : []);
      const phone = startPhone(await host.offer(), wire);
      try {
        await until(async () => (await host.view()).devices.length === 1);
        assert.notEqual(phone.pairing().secret, null);
        await host.offer();
        wire.change = ({ bytes }) => [bytes];
        wire.cut();
        await phone.ready();
        assert.equal(phone.pairing().secret, null);
        assert.equal((await host.view()).devices.length, 1);
      } finally {
        phone.host.stop();
      }
    }));

  test("a Host whose room was taken over waits for the person", () =>
    withHost(1, async (host) => {
      const { room_secret: secret } = await host.settings();
      const name = createHash("sha256")
        .update(Buffer.from(secret, "base64url"))
        .digest("base64url");
      const headers = { Authorization: `Bearer ${secret}` };
      const options = { headers } as unknown as string[];
      const other = new WebSocket(`${relay.url}/host/${name}`, options);
      const isReplaced = new Promise((resolve) => other.addEventListener("message", resolve));
      const link = async () => (await host.view()).link;
      await until(async () => (await link()).state === "failed");
      assert.match(englishOf((await link()).reason!), /another viiiv/);
      await new Promise((resolve) => setTimeout(resolve, 1_500));
      assert.equal((await link()).state, "failed");
      assert.equal(other.readyState, WebSocket.OPEN);
      await host.run(`relay ${relay.url}`);
      await until(async () => (await link()).state === "online");
      await isReplaced;
    }));

  test("a restarted Host still knows the phone and repeats nothing", () =>
    withHost(1, async (host, start) => {
      const phone = await start();
      phone.wire.change = ({ isSent, bytes }) => (isSent ? [bytes] : []);
      const edit = phone.edit(1, "once");
      phone.workspace().insert(null, "line", [""]);
      await until(async () => (await host.rows(0, 9)).total === 2);
      await host.restart();
      phone.wire.change = ({ bytes }) => [bytes];
      phone.wire.cut();
      assert.equal(await edit, undefined);
      await until(() => phone.workspace().waiting.get() === 0);
      assert.equal(phone.workspace().rows.view().total, 2);
      assert.equal((await host.rows(0, 9)).total, 2);
      assert.equal(phone.text(1), "once");
    }));

  test("50,000 rows over a slow connection: opening, scrolling, typing and T4", (t) =>
    withHost(50_000, async (host, start) => {
      const phone = await start(createWire(ROUND_TRIP_MS));
      const { rows, show, slots } = phone.workspace();
      assert.equal(rows.view().total, 50_000);
      const sizes = () => phone.wire.frames.reduce((sum, { bytes }) => sum + bytes.length, 0);
      const sentFrames = () => phone.wire.frames.filter(({ isSent }) => isSent).length;
      const sizeBefore = sizes();
      const framesBefore = sentFrames();
      const scroll = await measure(
        () => [10_000, 20_000, 30_000, 40_000].forEach((at) => show(at, 300)),
        () => rows.view().start === 40_000,
      );
      t.diagnostic(`scrolling to row 40,000: ${seconds(scroll)}, ${sizes() - sizeBefore} bytes`);
      // Round trips are counted, because a busy machine makes any time longer.
      assert.equal(sentFrames() - framesBefore, 2);
      assert.equal(phone.text(40_001), "これは40001行目の台詞です。");

      const typed = performance.now();
      slots.input("text:40001", "typed");
      const shown = performance.now() - typed;
      assert.equal(slots.get("text:40001")?.value, "typed");
      const commit = await measure(
        () => void slots.commit("text:40001"),
        () => slots.get("text:40001") === undefined,
      );
      t.diagnostic(`typing: ${shown.toFixed(2)} ms, commit: ${seconds(commit)}`);
      assert.equal(sentFrames() - framesBefore, 3);

      phone.wire.isDown = true;
      phone.wire.cut();
      await host.run("text 40002 changed meanwhile");
      const offline = phone.edit(40_003, "sent again");
      const reconnected = await measure(
        () => {
          phone.wire.isDown = false;
          phone.host.wake();
        },
        () => phone.text(40_002) === "changed meanwhile",
      );
      t.diagnostic(`T4 with a round trip of ${ROUND_TRIP_MS} ms: ${seconds(reconnected)}`);
      assert.ok(reconnected < 2_000);
      assert.equal(await offline, undefined);
      assert.equal(rows.view().start, 40_000);
    }));
});

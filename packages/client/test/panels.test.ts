import assert from "node:assert/strict";
import { test } from "node:test";

import type { Panel, SurfaceView } from "../src/panel.ts";
import { createPanels } from "../src/panels.ts";
import { createSelection } from "../src/selection.ts";

const panelOf = (view: SurfaceView, ver: number, tree: Panel["plugins"] = []): Panel => ({
  ver,
  view,
  row: null,
  plugins: tree,
});
const plugin = { plugin: "a", tree: null, error: null, isStopped: false, isBusy: true };
const flush = () => new Promise<void>((resolve) => queueMicrotask(resolve));

function setUp(selected: number | null = 1) {
  const selection = createSelection(selected);
  let changes = 0;
  const panels = createPanels(selection, () => changes++);
  return { selection, panels, changes: () => changes };
}

test("only what somebody looks at is wanted, and each view once", async () => {
  const { selection, panels, changes } = setUp();
  const stop = panels.subscribe({ surface: "inspector" }, () => {});
  panels.subscribe({ surface: "inspector", row: 1 }, () => {});
  panels.subscribe({ surface: "bottom-panel" }, () => {});
  await flush();
  assert.equal(changes(), 1);
  const [inspector, timeline] = [
    { surface: "inspector", row: 1 },
    { surface: "bottom-panel", row: 1 },
  ];
  assert.deepEqual(panels.wanted(), [inspector, inspector, timeline]);
  assert.deepEqual(panels.take("inspector"), [inspector]);
  assert.deepEqual(panels.take("inspector"), [], "nothing is asked twice");
  selection.select(2);
  assert.deepEqual(panels.take("inspector"), [{ ...inspector, row: 2 }]);
  assert.deepEqual(panels.take("bottom-panel"), [{ ...timeline, row: 2 }]);
  panels.forget(({ surface }) => surface === "bottom-panel");
  assert.deepEqual(panels.take("inspector"), []);
  assert.deepEqual(panels.take("bottom-panel"), [{ ...timeline, row: 2 }]);
  stop();
  await flush();
  selection.select(null);
  assert.deepEqual(panels.wanted(), [inspector, { ...timeline, row: null }]);
});

test("a panel stays until the next one is there, and leaves with its row", async () => {
  const { selection, panels } = setUp();
  let notified = 0;
  panels.subscribe({ surface: "inspector" }, () => notified++);
  const view = { surface: "inspector", row: 1 } as const;
  panels.receive(view, panelOf(view, 1));
  const first = panels.get({ surface: "inspector" });
  selection.select(2);
  panels.receive(view, panelOf(view, 9, [plugin]));
  assert.equal(panels.get({ surface: "inspector" }), first, "it came too late");
  panels.wanted();
  assert.equal(panels.get({ surface: "inspector" }), first);
  selection.select(null);
  panels.wanted();
  assert.equal(panels.get({ surface: "inspector" }), null);
  assert.equal(notified, 2);
});

test("a panel that only got a new version notifies nobody but counts as seen", () => {
  const { selection, panels } = setUp();
  let notified = 0;
  panels.subscribe({ surface: "inspector" }, () => notified++);
  const view = { surface: "inspector", row: 1 } as const;
  panels.receive(view, panelOf(view, 1, [plugin]));
  panels.receive(view, panelOf(view, 3, [structuredClone(plugin)]));
  assert.equal(notified, 1);
  assert.equal(panels.seen(view), 3);
  panels.confirm(5);
  assert.equal(panels.seen(view), 5);
  selection.select(2);
  panels.confirm(7);
  assert.equal(panels.seen(view), 5, "nobody asks for it anymore");
  assert.equal(panels.seen({ ...view, row: 2 }), undefined);
});

test("a place that goes and comes back in one render keeps its panel", async () => {
  const { panels } = setUp();
  const place = { surface: "inspector" } as const;
  const stop = panels.subscribe(place, () => {});
  const view = { ...place, row: 1 };
  panels.receive(view, panelOf(view, 1));
  stop();
  panels.subscribe(place, () => {})();
  const again = panels.subscribe(place, () => {});
  await flush();
  assert.notEqual(panels.get(place), null);
  again();
  await flush();
  assert.equal(panels.get(place), null);
});

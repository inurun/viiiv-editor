import { expect, test, vi } from "vitest";

import { createSession } from "../src/session";

const { panels } = vi.hoisted(() => ({
  panels: new Map<number | null, PromiseWithResolvers<unknown>>(),
}));

vi.mock("../src/ipc", () => ({
  scriptIpc: () => ({
    selectRow: async () => {},
    panel({ row }: { row: number | null }) {
      const panel = Promise.withResolvers<unknown>();
      panels.set(row, panel);
      return panel.promise;
    },
  }),
}));

vi.stubGlobal("requestAnimationFrame", () => 0);

const panel = (id: number) => ({
  ver: 0,
  view: { surface: "inspector", row: id },
  row: { id, kind: "line", text: "" },
  plugins: [],
});

test("a failed load does not stop the panel of the row selected meanwhile", async () => {
  const session = createSession({ projectId: "default", scriptId: "default" });
  session.select(1);
  session.select(2);
  panels.get(1)!.reject(new Error("first"));
  await vi.waitFor(() => expect(panels.has(2)).toBe(true));
  panels.get(2)!.resolve(panel(2));
  await vi.waitFor(() => expect(session.panel.get()).toEqual(panel(2)));
  expect(session.error.get()).toBe("");
});

test("a failed load is reported and the next one starts again", async () => {
  const session = createSession({ projectId: "default", scriptId: "default" });
  session.select(3);
  panels.get(3)!.reject(new Error("only"));
  await vi.waitFor(() => expect(session.error.get()).toBe("Error: only"));
  session.select(4);
  panels.get(4)!.resolve(panel(4));
  await vi.waitFor(() => expect(session.panel.get()).toEqual(panel(4)));
});

test("a row that is gone leaves the selection, and the surface stays", async () => {
  const session = createSession({ projectId: "default", scriptId: "default" });
  session.look("bottom-panel");
  const timeline = { surface: "bottom-panel", row: null };
  const shown = { ver: 0, view: timeline, row: null, plugins: [] };
  panels.get(null)!.resolve(shown);
  await vi.waitFor(() => expect(session.panel.get()).toEqual(shown));
  panels.delete(null);
  session.select(5);
  await vi.waitFor(() => expect(panels.has(5)).toBe(true));
  panels.get(5)!.resolve(null);
  await vi.waitFor(() => expect(panels.has(null)).toBe(true));
  expect(session.selection.get()).toBe(null);
  shown.ver = 1;
  panels.get(null)!.resolve({ ...shown });
  await vi.waitFor(() => expect(session.panel.get()).toEqual(shown));
});

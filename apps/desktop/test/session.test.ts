import { expect, test, vi } from "vitest";

import { createSession } from "../src/session";

const { panels } = vi.hoisted(() => ({
  panels: new Map<number, PromiseWithResolvers<unknown>>(),
}));

vi.mock("../src/ipc", () => ({
  scriptIpc: () => ({
    selectRow: async () => {},
    panel(row: number) {
      const panel = Promise.withResolvers<unknown>();
      panels.set(row, panel);
      return panel.promise;
    },
  }),
}));

vi.stubGlobal("requestAnimationFrame", () => 0);

const panel = (id: number) => ({ ver: 0, row: { id, kind: "line", text: "" }, plugins: [] });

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

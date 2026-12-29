import type { SurfaceView } from "@viiiv/client";
import { expect, test, vi } from "vitest";

import { createSession } from "../src/session";

const { asked, keyOf } = vi.hoisted(() => ({
  asked: new Map<string, PromiseWithResolvers<unknown>>(),
  keyOf: ({ surface, row }: { surface: string; row: number | null }) => `${surface}:${row}`,
}));

vi.mock("../src/ipc", () => ({
  scriptIpc: () => ({
    selectRow: async () => {},
    panels(views: SurfaceView[]) {
      const answers = views.map((view) => {
        const answer = Promise.withResolvers<unknown>();
        asked.set(keyOf(view), answer);
        return answer.promise;
      });
      return Promise.all(answers);
    },
  }),
}));

vi.stubGlobal("requestAnimationFrame", () => 0);

const panel = (view: SurfaceView, ver = 0) => ({
  ver,
  view,
  row: view.row === null ? null : { id: view.row, kind: "line", text: "" },
  plugins: [],
});
const inspector = (row: number) => ({ surface: "inspector", row }) as const;

async function start() {
  asked.clear();
  const session = createSession({ projectId: "default", scriptId: "default" });
  session.panels.subscribe({ surface: "inspector" }, () => {});
  // The first look asks at the end of the render.
  await Promise.resolve();
  const shown = () => session.panels.get({ surface: "inspector" });
  const isAsked = (view: SurfaceView) =>
    vi.waitFor(() => {
      const answer = asked.get(keyOf(view));
      if (!answer) throw new Error("not asked");
      return answer;
    });
  return { session, shown, isAsked };
}

test("a failed load does not stop the panel of the row selected meanwhile", async () => {
  const { session, shown, isAsked } = await start();
  session.select(1);
  const first = await isAsked(inspector(1));
  session.select(2);
  first.reject(new Error("first"));
  (await isAsked(inspector(2))).resolve(panel(inspector(2)));
  await vi.waitFor(() => expect(shown()).toEqual(panel(inspector(2))));
  expect(session.error.get()).toBe("");
});

test("a failed load is reported and the next one starts again", async () => {
  const { session, shown, isAsked } = await start();
  session.select(3);
  (await isAsked(inspector(3))).reject(new Error("only"));
  await vi.waitFor(() => expect(session.error.get()).toBe("Error: only"));
  session.select(4);
  (await isAsked(inspector(4))).resolve(panel(inspector(4)));
  await vi.waitFor(() => expect(shown()).toEqual(panel(inspector(4))));
});

test("a row that is gone leaves the selection, and what is about the Script stays", async () => {
  const { session, shown, isAsked } = await start();
  const timeline = { surface: "bottom-panel", row: null } as const;
  session.panels.subscribe(timeline, () => {});
  (await isAsked(timeline)).resolve(panel(timeline));
  await vi.waitFor(() => expect(session.panels.get(timeline)).not.toBeNull());
  session.select(5);
  (await isAsked(inspector(5))).resolve(null);
  await vi.waitFor(() => expect(session.selection.get()).toBe(null));
  await vi.waitFor(() => expect(shown()).toBeNull());
  expect(session.panels.get(timeline)).toEqual(panel(timeline));
});

test("a plugin that does not answer holds up only its own surface", async () => {
  const { session, shown, isAsked } = await start();
  session.panels.subscribe({ surface: "bottom-panel", row: null }, () => {});
  session.panels.subscribe({ surface: "line-row", row: 1 }, () => {});
  session.select(1);
  await isAsked({ surface: "bottom-panel", row: null });
  await isAsked({ surface: "line-row", row: 1 });
  (await isAsked(inspector(1))).resolve(panel(inspector(1)));
  await vi.waitFor(() => expect(shown()).toEqual(panel(inspector(1))));
});

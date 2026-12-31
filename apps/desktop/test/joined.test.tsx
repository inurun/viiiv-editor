// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  createPanels,
  createPeople,
  createPlayback,
  createRows,
  createSelection,
  createValue,
  NO_REVIEW,
  type Account,
  type PluginShortcuts,
  type Shortcut,
  type Store,
  type Workspace,
} from "@viiiv/client";
import { setLanguage, type Text } from "@viiiv/i18n";
import { createSlots } from "@viiiv/ui-tree";
import { act } from "react";
import { createRoot } from "react-dom/client";
import { beforeAll, expect, test, vi } from "vitest";

import { speaker } from "../src/player";
import { JoinedView } from "../src/shell/JoinedView";

const { connected } = vi.hoisted(() => ({ connected: { host: {} as object } }));
vi.mock("@viiiv/remote", () => ({ connectHost: () => connected.host }));

const selection = createSelection();
const rows: Workspace["rows"] = createRows();
rows.load({ start: 0, total: 1, rows: [{ id: 1, kind: "line", text: "共有した台詞" }] });
const people = createPeople();
people.load([{ id: 1, name: "所有者の PC", role: "owner", row: 1 }]);
const workspace: Workspace = {
  at: { projectId: "shared", scriptId: "第1話" },
  rows,
  selection,
  panels: createPanels(selection, () => {}),
  people,
  slots: createSlots(async () => {}),
  waiting: createValue(0),
  error: createValue(""),
  history: createValue({ canUndo: false, canRedo: false }),
  review: createValue(NO_REVIEW),
  notes: createValue(null),
  showNotes: () => () => {},
  accept: async () => true,
  dismiss: async () => true,
  stopCheck: () => {},
  range: () => ({ start: 0, count: 100 }),
  show: () => {},
  select: selection.select,
  act: () => {},
  insert: async () => 2,
  remove: async () => true,
  hold: () => () => {},
  undo: () => {},
  redo: () => {},
  duplicate: async () => true,
  merge: async () => true,
  move: async () => true,
  setSlots: async () => true,
  texts: async () => [],
  search: async () => [{ index: 0, id: 1, text: "共有した台詞" }],
  replace: async () => true,
  outline: async () => [],
  exporting: createValue(null),
  notices: createValue([]),
  playback: createPlayback({
    ...speaker,
    heard: async () => ({ lengthMs: 0, line: null }),
    load: async () => new Uint8Array(),
    save: async () => {},
    report: () => {},
  }),
  voices: createValue({ missing: 2, making: null, failed: null, lengthMs: 61_000 }),
  watchVoices: () => () => {},
  updateVoices: async () => {},
  stopVoices: () => {},
  artifact: async () => new Uint8Array(),
};

const describeScripts = vi.fn(async () => []);
const state = createValue("online");
const shortcuts = createValue<readonly PluginShortcuts[] | null>(null);
const notice = createValue<Text>("");
const project = {
  id: "shared",
  name: "借りた Project",
  scripts: ["第1話"],
  canCreateScripts: false,
  canOrganize: false,
  isMissing: false,
};
const access = createValue({ role: "guest", canCreateProjects: false, projects: [project] });
connected.host = {
  state,
  access,
  workspace: createValue(workspace),
  notice,
  store: createValue<Store | null>(null),
  account: createValue<Account | null>(null),
  shortcuts,
  describeScripts,
  open: () => {},
  wake: () => {},
};

const container = document.body.appendChild(document.createElement("div"));
const buttons = () => [...container.querySelectorAll("button")].map((it) => it.textContent);
const tab = (label: string) =>
  [...container.querySelectorAll<HTMLElement>("[role=tab]")].find(
    (it) => it.textContent === label,
  )!;
const press = (label: string) =>
  act(async () =>
    [...container.querySelectorAll("button")].find((it) => it.textContent === label)!.click(),
  );

beforeAll(async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  const pairing = { relay: "", room: "", hostKey: "", deviceKey: "", secret: null };
  await act(async () =>
    createRoot(container).render(
      <QueryClientProvider client={new QueryClient()}>
        <JoinedView host={{ id: "a", name: "書斎の PC", me: "PC", pairing, last: null }} />
      </QueryClientProvider>,
    ),
  );
});

test("a guest writes, but neither invites nor manages", async () => {
  expect(container.querySelector("header")!.textContent).toContain("書斎の PC · Guest");
  expect(container.querySelector("[data-row]")!.textContent).toContain("所有者の PC");
  for (const label of ["Share", "New script"]) expect(buttons()).not.toContain(label);
  await press("借りた Project");
  const nav = container.querySelector("nav")!.textContent;
  expect(nav).not.toContain("Plugins");
  expect(nav).not.toContain("Store");
  await press("Settings");
  await act(async () => tab("Keybindings").click());
  expect(container.textContent).toContain("Only an owner of the PC");
  // The keys of this PC count here, but only a window of its own can change them.
  expect(container.querySelector("[aria-label=Undo]")!.textContent).toContain("Ctrl+Z");
  expect(buttons()).not.toContain("Clear");
  await press("Back");
  await press("第1話");
});

test("the Script of another PC is searched, played and voiced as one of this PC", async () => {
  const bar = () => container.querySelector(".playback")!.textContent;
  expect(bar()).toContain("Update 2 voices");
  expect(bar()).toContain("/ 1:01");
  await act(async () => tab("Find").click());
  const field = container.querySelector<HTMLInputElement>("form[role=search] input")!;
  const setValue = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!;
  await act(async () => {
    setValue.call(field, "共有");
    field.dispatchEvent(new Event("input", { bubbles: true }));
  });
  await act(async () => field.form!.requestSubmit());
  expect(container.querySelector(".matches mark")!.textContent).toBe("共有");
});

test("nothing is written while the other PC is out of reach", async () => {
  const line = () => container.querySelector<HTMLInputElement>("[aria-label='row 1']")!;
  expect(line().readOnly).toBe(false);
  await act(async () => state.set("connecting"));
  expect(container.textContent).toContain("Reconnecting…");
  expect(line().readOnly).toBe(true);
  expect(container.querySelector<HTMLInputElement>("[aria-label='Next line']")!.disabled).toBe(
    true,
  );
  await act(async () => state.set("online"));
  expect(line().readOnly).toBe(false);
});

const exportSubtitles = () =>
  act(async () => {
    const init = { key: "s", ctrlKey: true, shiftKey: true, bubbles: true };
    document.body.dispatchEvent(new KeyboardEvent("keydown", init));
  });

test("a guest runs only the shortcuts that the Host tells about", async () => {
  await act(async () => state.set("online"));
  const run = vi.spyOn(workspace, "act").mockImplementation(() => {});
  await exportSubtitles();
  expect(run).not.toHaveBeenCalled();

  const view = { surface: "export-target", row: null } as const;
  const shortcut: Shortcut = {
    name: "export",
    title: "Export subtitles",
    description: null,
    keys: "Mod+Shift+S",
    when: "script",
    surface: view.surface,
    action: "export",
  };
  const plugin = { id: "viiiv.subtitle", name: "Subtitles", tier: "built-in" } as const;
  await act(async () => shortcuts.set([{ ...plugin, shortcuts: [shortcut] }]));
  await exportSubtitles();
  expect(run).toHaveBeenCalledExactlyOnceWith(view, plugin.id, "export");
  await act(async () => shortcuts.set([]));
  await exportSubtitles();
  expect(run).toHaveBeenCalledOnce();
});

test("what the Host says is read in the language of this device", async () => {
  const failure = { en: "the row is gone", ja: "この行はもうありません" };
  await act(async () => notice.set(failure));
  expect(container.textContent).toContain(failure.en);
  await act(async () => setLanguage("ja"));
  expect(container.textContent).toContain(failure.ja);
  expect(container.textContent).not.toContain(failure.en);
  expect(container.querySelector("header")!.textContent).toContain("書斎の PC · ゲスト");
  await act(async () => setLanguage("en"));
});

test("the Host is not asked about the Scripts of no Project", async () => {
  const shared = access.get();
  await press("借りた Project");
  expect(describeScripts).toHaveBeenCalled();
  describeScripts.mockClear();
  await act(async () => access.set({ ...shared, projects: [] }));
  expect(container.textContent).toContain("Scripts");
  expect(describeScripts).not.toHaveBeenCalled();
  await act(async () => access.set(shared));
});

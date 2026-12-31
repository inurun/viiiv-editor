import {
  arrange,
  createEdits,
  createHeld,
  createPanels,
  createPeople,
  createRows,
  createSelection,
  createValue,
  kindOf,
  mockRender,
  mockRewrite,
  NO_HISTORY,
  sendTime,
  slotTarget,
  TOP,
  type Kind,
  type ChosenNotes,
  type NewSpeaker,
  type Note,
  type NotesList,
  type NotesQuery,
  type Panel,
  type PluginPanel,
  type Row,
  type SurfaceView,
  type Time,
  type Workspace,
} from "@viiiv/client";
import { currentWords, everywhere, textOf, type Text } from "@viiiv/i18n";
import {
  accentTree,
  type AccentLine,
  type Slots,
  type SlotValue,
  type UiNode,
} from "@viiiv/ui-tree";

import { createJobs } from "./mockJobs";
import { tracer } from "./trace";

const ROW_COUNT = 50_000;
const ROUND_TRIP_MS = 200;
const MAX_MATCHES = 100;
// Rows far enough apart that some are on every screen.
const NOTED_EVERY = 50;
const SUGGESTED_AT = 25;
const CONFLICT = "another device changed this first";

type Line = AccentLine & { kind: Kind; time?: Time; speaker?: string | undefined };
type Speaker = { id: string; name: string };
// `lines` has only those that are not as they were at first. Nothing in a state changes, so undo goes back to an old one.
type State = {
  ids: readonly number[];
  lines: ReadonlyMap<number, Line>;
  cast: readonly Speaker[];
  dismissed: ReadonlySet<number>;
};

const arrive = () => new Promise((resolve) => setTimeout(resolve, ROUND_TRIP_MS));

const root = { id: "root", parent: null, kind: "stack", direction: "row" } as const;

const plugin = (id: string, tree: UiNode[]): PluginPanel => ({
  plugin: id,
  tree,
  error: null,
  isStopped: false,
  isBusy: false,
});

const button = (label: string, action: string): UiNode[] => [
  root,
  { id: action, parent: "root", kind: "button", label, action },
];

const voiceTree = (): UiNode[] => [
  root,
  ...["C", "D"].map((name): UiNode => ({
    id: `voice:${name}`,
    parent: "root",
    kind: "text",
    text: name,
  })),
];

const valueOf = (slot: string, value: SlotValue): Partial<Line> => ({
  [slot]: slot === "speaker" ? (value as readonly string[] | null)?.[0] : (value ?? undefined),
});

// Stands in for a Host while there is none to connect to.
export function createMock() {
  let state: State = {
    ids: Array.from({ length: ROW_COUNT }, (_, at) => at + 1),
    lines: new Map(),
    cast: [
      { id: "a", name: "A" },
      { id: "b", name: "B" },
    ],
    dismissed: new Set(),
  };
  let nextId = ROW_COUNT + 1;
  let ver = 0;
  // When somebody else changed the text of a row last.
  const changedAt = new Map<number, number>();
  let undo: State[] = [];
  let redo: State[] = [];
  let range = { start: 0, count: 100 };
  const rows = createRows<Row>();
  const selection = createSelection(1);
  const people = createPeople();
  const later = () => void arrive().then(refresh);
  const panels = createPanels(selection, later);
  const held = createHeld(later);
  const waiting = createValue(0);
  const error = createValue<Text>("");
  const history = createValue(NO_HISTORY);
  const notes = createValue<NotesList | null>(null);
  let listed: NotesQuery | null = null;
  const jobs = createJobs({ ids: () => state.ids, refresh: () => refresh() });
  const { review } = jobs;

  const line = (id: number): Line =>
    state.lines.get(id) ?? { id, kind: "line", text: currentWords().mobile.mockLine(id) };

  // What is said about a text is gone once somebody has changed the text.
  function notesOf(id: number): Note[] {
    const at = id % NOTED_EVERY;
    if (id > ROW_COUNT || (at !== 0 && at !== SUGGESTED_AT) || state.dismissed.has(id)) return [];
    const { text } = line(id);
    if (text !== currentWords().mobile.mockLine(id)) return [];
    const note = { id, plugin: "mock-check", category: everywhere((t) => t.categories.writing) };
    if (at === 0) {
      return [{ ...note, start: 0, end: 0, message: everywhere((t) => t.mobile.mockIssue) }];
    }
    const end = text.length;
    const message = everywhere((t) => t.mobile.mockSuggestion);
    return [{ ...note, start: end - 1, end, message, replacement: "!" }];
  }

  function row(id: number): Row {
    const { kind, text, time } = line(id);
    const found = notesOf(id);
    return { id, kind, text, ...(time && { time }), ...(found.length > 0 && { notes: found }) };
  }

  function list() {
    const all = state.ids.flatMap((id, index) =>
      notesOf(id).map((note) => ({ index, row: id, text: line(id).text, note })),
    );
    const suggestions = all.filter(({ note }) => kindOf(note) === "suggestion");
    const issues = all.length - suggestions.length;
    const { issues: before, suggestions: was } = review.get();
    if (issues !== before || suggestions.length !== was) {
      review.set({ ...review.get(), issues, suggestions: suggestions.length });
    }
    if (!listed) return;
    const { kind, start, count } = listed;
    const found = all.filter(({ note }) => kindOf(note) === kind);
    notes.set({
      query: listed,
      start,
      total: found.length,
      last: Math.max(0, ...found.map(({ note }) => note.id)),
      categories: found.length > 0 ? [everywhere((t) => t.categories.writing)] : [],
      notes: found.slice(start, start + count),
    });
  }

  function refresh() {
    const { ids } = state;
    const known = new Set(ids);
    held.leave(held.take().filter((id) => !known.has(id)));
    const { start, count } = range;
    const selected = selection.get();
    if (selected !== null && !known.has(selected)) selection.select(null);
    const pinned = selection.get();
    const shown = ids.slice(start, start + count).map(row);
    rows.load({ start, total: ids.length, rows: shown, pinned: pinned ? [row(pinned)] : [] });
    for (const view of panels.wanted()) panels.receive(view, panelOf(view));
    list();
  }

  function speakerTree({ speaker }: Line): UiNode[] {
    const options = state.cast.map(({ id, name }) => ({ value: id, label: name }));
    const values = options.some(({ value }) => value === speaker) ? [speaker!] : [];
    const label = currentWords().speakers;
    return [
      root,
      {
        id: "speaker",
        parent: "root",
        kind: "toggle-group",
        slot: "speaker",
        label,
        values,
        options,
        isMultiple: false,
      },
    ];
  }

  function markTree({ speaker }: Line): UiNode[] {
    const name = state.cast.find(({ id }) => id === speaker)?.name;
    return [
      root,
      ...(name ? [{ id: "name", parent: "root", kind: "text", text: name } as const] : []),
    ];
  }

  const castTree = (): UiNode[] => [
    { ...root, direction: "column" },
    ...state.cast.map(({ id, name }): UiNode => ({
      id: `name:${id}`,
      parent: "root",
      kind: "text-field",
      slot: `name:${id}`,
      label: name,
      value: name,
      placeholder: "",
      isMultiline: false,
    })),
    { id: "add", parent: "root", kind: "button", label: currentWords().add, action: "add" },
  ];

  function pluginsAt({ surface, row: id }: SurfaceView): PluginPanel[] {
    if (surface === "bottom-panel") return [plugin("mock-timeline", jobs.timeline())];
    if (surface === "review-panel") {
      return [plugin("mock-check", button(currentWords().surfaces["review-panel"], "check"))];
    }
    if (surface === "export-target") {
      const last = jobs.exporting.get();
      const shown = plugin("mock-export", button(currentWords().export, "export"));
      return [{ ...shown, ...(last && { export: last }) }];
    }
    if (surface === "speaker-picker") {
      return [plugin("mock-cast", castTree()), plugin("mock-voices", voiceTree())];
    }
    if (id === null || line(id).kind === "section") return [];
    if (surface === "line-form") return [plugin("mock-cast", speakerTree(line(id)))];
    if (surface === "line-row") return [plugin("mock-cast", markTree(line(id)))];
    if (surface !== "inspector") return [];
    // A slot has the same name in every line, so that several lines can be changed at once.
    const tree = accentTree(line(id)).map((node) =>
      "slot" in node ? { ...node, slot: node.slot.split(":")[0]! } : node,
    );
    return [plugin("mock", tree)];
  }

  const panelOf = (view: SurfaceView): Panel => ({
    ver,
    view,
    row: view.row === null ? null : row(view.row),
    plugins: pluginsAt(view),
  });

  function request(run: () => void) {
    const send = async () => {
      waiting.set(waiting.get() + 1);
      await arrive();
      waiting.set(waiting.get() - 1);
      try {
        run();
      } finally {
        refresh();
      }
    };
    return tracer ? tracer.measure("host.commit", send, { delayMs: ROUND_TRIP_MS }) : send();
  }

  async function attempt(run: () => void) {
    error.set("");
    try {
      await request(run);
      return true;
    } catch (reason) {
      error.set(textOf(reason));
      return false;
    }
  }

  const remember = () => history.set({ canUndo: undo.length > 0, canRedo: redo.length > 0 });

  function edit(next: Partial<State>) {
    undo.push(state);
    redo = [];
    state = { ...state, ...next };
    ver++;
    remember();
  }

  function replay(from: State[], to: State[]) {
    const next = from.pop();
    if (!next) return;
    to.push(state);
    state = next;
    ver++;
    remember();
  }

  const withLines = (changed: readonly Line[]) =>
    new Map([...state.lines, ...changed.map((next) => [next.id, next] as const)]);

  const change = (ids: readonly number[], next: Partial<Line>) =>
    edit({ lines: withLines(ids.map((id) => ({ ...line(id), ...next }))) });

  function insertAt(at: number, added: readonly Line[]) {
    const ids = state.ids.toSpliced(at, 0, ...added.map(({ id }) => id));
    edit({ ids, lines: withLines(added) });
  }

  function rewrite(text: string, base: number) {
    if (Math.max(0, ...changedAt.values()) > base) throw CONFLICT;
    return mockRewrite(state.ids.map(line), state.cast, text, ver);
  }

  const inOrder = (chosen: readonly number[]) => {
    const wanted = new Set(chosen);
    return state.ids.filter((id) => wanted.has(id));
  };

  function setCast(slot: string, value: SlotValue) {
    if (slot === "add") {
      const added = (value as readonly string[]).map((it) => JSON.parse(it) as NewSpeaker);
      return edit({ cast: [...state.cast, ...added.map(({ id, name }) => ({ id, name }))] });
    }
    const renamed = slot.slice("name:".length);
    const name = value as string;
    edit({ cast: state.cast.map((it) => (it.id === renamed ? { ...it, name } : it)) });
  }

  const answer = (chosen: ChosenNotes, isAccepted: boolean) =>
    attempt(() => {
      const answered =
        chosen.type === "one"
          ? [chosen.row]
          : state.ids.filter((id) =>
              notesOf(id).some((note) => kindOf(note) === chosen.kind && note.id <= chosen.last),
            );
      if (!isAccepted) return edit({ dismissed: new Set([...state.dismissed, ...answered]) });
      const changed = answered.flatMap((id) =>
        notesOf(id).map(({ start, end, replacement = "" }) => {
          const { text } = line(id);
          return { ...line(id), text: text.slice(0, start) + replacement + text.slice(end) };
        }),
      );
      edit({ lines: withLines(changed) });
    });

  const slots: Slots = createEdits(
    () => ver,
    async (key, value, base) => {
      const target = slotTarget(key);
      if (target.type === "time") {
        await sendTime(slots, { ...target, value }, line(target.row).time, (time) =>
          request(() => change([target.row], { time })),
        );
        return;
      }
      await request(() => {
        if (target.type === "plugin") {
          const { view, slot } = target;
          if (view.row === null) return setCast(slot, value);
          return change([view.row], valueOf(slot, value));
        }
        if (value === "") throw everywhere((t) => t.mobile.mockEmpty);
        if ((changedAt.get(target.row) ?? 0) > base) throw CONFLICT;
        change([target.row], { text: value as string });
      });
    },
  );

  refresh();

  const workspace: Workspace = {
    at: { projectId: "mock", scriptId: "mock" },
    rows,
    selection,
    panels,
    people,
    slots: tracer?.slots(slots) ?? slots,
    waiting,
    error,
    range: () => range,
    show(start, count) {
      range = { start, count };
      later();
    },
    select(id) {
      selection.select(id);
      later();
    },
    act: ({ row: id }, _, action) =>
      void attempt(() => {
        if (action === "export") jobs.startExport();
        if (action === "check") jobs.startCheck();
        if (id === null) return;
        const { pitch: _pitch, speed: _speed, ...rest } = line(id);
        edit({ lines: new Map([...state.lines, [id, rest]]) });
      }),
    async insert(after, kind, texts, like) {
      let last: number | null = null;
      await attempt(() => {
        const speaker = like === undefined ? undefined : line(like).speaker;
        const added = texts.map((text) => ({ id: nextId++, kind, text, speaker }));
        const { ids } = state;
        insertAt(after === null ? ids.length : after === TOP ? 0 : ids.indexOf(after) + 1, added);
        last = added.at(-1)?.id ?? null;
      });
      return last;
    },
    remove: (removed) =>
      attempt(() => {
        const gone = new Set(removed);
        edit({ ids: state.ids.filter((id) => !gone.has(id)) });
      }),
    duplicate: (chosen) =>
      attempt(() => {
        const originals = inOrder(chosen);
        const copies = originals.map((id) => ({ ...line(id), id: nextId++ }));
        insertAt(state.ids.indexOf(originals.at(-1)!) + 1, copies);
      }),
    merge: (chosen) =>
      attempt(() => {
        const [first, ...others] = inOrder(chosen).map(line);
        const gone = new Set(others.map(({ id }) => id));
        const text = [first!, ...others].map((it) => it.text).join("");
        edit({
          ids: state.ids.filter((id) => !gone.has(id)),
          lines: withLines([{ ...first!, text }]),
        });
      }),
    move: (chosen, after) =>
      attempt(() =>
        edit({ ids: arrange(state, new Set(chosen), after ?? state.ids.at(-1) ?? TOP) }),
      ),
    setSlots: ({ slot }, chosen, value) => attempt(() => change(chosen, valueOf(slot, value))),
    texts: async (chosen) => inOrder(chosen).map((id) => line(id).text),
    async search(query) {
      await arrive();
      const found = state.ids.flatMap((id, index) => {
        const { text } = line(id);
        return text.includes(query) ? [{ index, id, text }] : [];
      });
      return found.slice(0, MAX_MATCHES);
    },
    replace: (query, replacement) =>
      attempt(() => {
        const found = state.ids.map(line).filter(({ text }) => text.includes(query));
        const changed = found.map((it) => ({
          ...it,
          text: it.text.replaceAll(query, replacement),
        }));
        edit({ lines: withLines(changed) });
      }),
    async scriptText() {
      await slots.commitAll();
      await arrive();
      return { ver, text: mockRender(state.ids.map(line), state.cast, currentWords().say) };
    },
    async previewText(text, base) {
      await arrive();
      const { plan, errors } = rewrite(text, base);
      return { plan, errors };
    },
    applyText: (text, base) =>
      request(() => {
        const { plan, errors, rows: written } = rewrite(text, base);
        if (!plan) throw errors[0]!.reason;
        const next = written.map(({ item, from }): Line => {
          const { kind, speaker } = item;
          return { ...from, id: from?.id ?? nextId++, kind, text: item.text, speaker };
        });
        edit({ ids: next.map(({ id }) => id), lines: new Map(next.map((it) => [it.id, it])) });
      }),
    outline: async () =>
      state.ids.flatMap((id, index) =>
        line(id).kind === "section" ? [{ index, id, text: line(id).text }] : [],
      ),
    notes,
    showNotes(query) {
      listed = query;
      later();
      return () => {
        if (listed !== query) return;
        listed = null;
        notes.set(null);
      };
    },
    accept: (chosen) => answer(chosen, true),
    dismiss: (chosen) => answer(chosen, false),
    ...jobs,
    hold: held.hold,
    history,
    undo: () => void attempt(() => replay(undo, redo)),
    redo: () => void attempt(() => replay(redo, undo)),
    artifact: async () => {
      throw everywhere((t) => t.mobile.mockSilent);
    },
  };

  return {
    ...workspace,
    // Somebody else changes a text.
    put({ id, text }: Pick<Line, "id" | "text">) {
      state = { ...state, lines: withLines([{ ...line(id), text }]) };
      changedAt.set(id, ++ver);
      refresh();
    },
  };
}

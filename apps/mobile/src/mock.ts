import {
  createPanels,
  createPeople,
  createRows,
  createSelection,
  createValue,
  NO_HISTORY,
  NO_REVIEW,
  slotTarget,
  type Kind,
  type Panel,
  type Row,
  type SurfaceView,
  type Workspace,
} from "@viiiv/client";
import { currentWords, everywhere, type Text } from "@viiiv/i18n";
import { accentTree, createSlots, type AccentLine } from "@viiiv/ui-tree";

import { tracer } from "./trace";

const ROW_COUNT = 50_000;
const ROUND_TRIP_MS = 200;

type Line = AccentLine & { kind: Kind };
type Step = () => Step;

const arrive = () => new Promise((resolve) => setTimeout(resolve, ROUND_TRIP_MS));

// Stands in for a Host while there is none to connect to.
export function createMock() {
  const ids = Array.from({ length: ROW_COUNT }, (_, at) => at + 1);
  const lines = new Map<number, Line>();
  const rows = createRows<Row>();
  const selection = createSelection(1);
  const people = createPeople();
  const panels = createPanels(selection, () => void arrive().then(refresh));
  const waiting = createValue(0);
  const error = createValue<Text>("");
  const history = createValue(NO_HISTORY);
  let range = { start: 0, count: 100 };
  let undo: Step[] = [];
  let redo: Step[] = [];

  const line = (id: number): Line =>
    lines.get(id) ?? { id, kind: "line", text: currentWords().mobile.mockLine(id) };

  function row(id: number): Row {
    const { kind, text } = line(id);
    return { id, kind, text };
  }

  function refresh() {
    const { start, count } = range;
    const selected = selection.get();
    const pinned = selected === null ? undefined : row(selected);
    const shown = ids.slice(start, start + count).map(row);
    rows.load({ start, total: ids.length, rows: shown, pinned: pinned ? [pinned] : [] });
    for (const view of panels.wanted()) panels.receive(view, panelOf(view));
  }

  function panelOf(view: SurfaceView): Panel {
    if (view.surface !== "inspector") return { ver: 0, view, row: null, plugins: [] };
    const tree = accentTree(line(view.row!));
    const plugin = { plugin: "mock", tree, error: null, isStopped: false, isBusy: false };
    return { ver: 0, view, row: row(view.row!), plugins: [plugin] };
  }

  function request(run: () => void) {
    const send = async () => {
      waiting.set(waiting.get() + 1);
      await arrive();
      waiting.set(waiting.get() - 1);
      run();
      refresh();
    };
    return tracer ? tracer.measure("host.commit", send, { delayMs: ROUND_TRIP_MS }) : send();
  }

  const replace =
    (next: Line): Step =>
    () => {
      const previous = line(next.id);
      lines.set(next.id, next);
      return replace(previous);
    };

  const insert =
    (at: number, added: readonly number[]): Step =>
    () => {
      ids.splice(at, 0, ...added);
      return remove(added);
    };

  // Removes rows that follow each other.
  const remove =
    (removed: readonly number[]): Step =>
    () => {
      const at = ids.indexOf(removed[0]!);
      ids.splice(at, removed.length);
      if (removed.some((id) => id === selection.get())) selection.select(null);
      return insert(at, removed);
    };

  const remember = () => history.set({ canUndo: undo.length > 0, canRedo: redo.length > 0 });

  function edit(step: Step) {
    undo.push(step());
    redo = [];
    remember();
  }

  function replay(from: Step[], to: Step[]) {
    const step = from.pop();
    if (step) to.push(step());
    remember();
  }

  const slots = createSlots((key, value) =>
    request(() => {
      const target = slotTarget(key);
      if (target.type === "text" && value === "") throw everywhere((t) => t.mobile.mockEmpty);
      const field = target.type === "plugin" ? target.slot.split(":")[0]! : "text";
      const id = target.type === "plugin" ? target.view.row! : target.row;
      edit(replace({ ...line(id), [field]: value ?? undefined }));
    }),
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
      void arrive().then(refresh);
    },
    select(id) {
      selection.select(id);
      void arrive().then(refresh);
    },
    act: ({ row: id }) =>
      void request(() => edit(replace({ ...line(id!), pitch: undefined, speed: undefined }))),
    async insert(after, kind, texts) {
      let last: number | null = null;
      await request(() => {
        const added = texts.map((text) => {
          const id = ROW_COUNT + lines.size + 1;
          lines.set(id, { id, kind, text });
          return id;
        });
        last = added.at(-1) ?? null;
        edit(insert(after === null ? ids.length : ids.indexOf(after) + 1, added));
      });
      return last;
    },
    async remove(removed) {
      await request(() => edit(remove(removed)));
      return true;
    },
    // This screen changes one row at a time.
    duplicate: async () => false,
    merge: async () => false,
    move: async () => false,
    setSlots: async () => false,
    texts: async () => null,
    search: async () => [],
    replace: async () => false,
    review: createValue(NO_REVIEW),
    notes: createValue(null),
    showNotes: () => () => {},
    accept: async () => false,
    dismiss: async () => false,
    stopCheck: () => {},
    // Nothing on this screen refers to a row that is not loaded.
    hold: () => () => {},
    history,
    undo: () => void request(() => replay(undo, redo)),
    redo: () => void request(() => replay(redo, undo)),
    artifact: async () => {
      throw everywhere((t) => t.mobile.mockSilent);
    },
  };

  return {
    ...workspace,
    put(text: Pick<Line, "id" | "text">) {
      lines.set(text.id, { ...line(text.id), ...text });
      refresh();
    },
  };
}

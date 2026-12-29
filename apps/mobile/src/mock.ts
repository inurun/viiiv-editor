import {
  createPeople,
  createRows,
  createSelection,
  createValue,
  slotTarget,
  type Kind,
  type Panel,
  type Row,
  type Surface,
  type Workspace,
} from "@viiiv/client";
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
  const surface = createValue<Surface>("inspector");
  const people = createPeople();
  const panel = createValue<Panel | null>(null);
  const waiting = createValue(0);
  const error = createValue("");
  let range = { start: 0, count: 100 };
  let undo: Step[] = [];
  let redo: Step[] = [];

  const line = (id: number): Line =>
    lines.get(id) ?? { id, kind: "line", text: `これは${id}行目の台詞です。` };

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
    const tree = selected === null ? [] : accentTree(line(selected));
    const plugin = { plugin: "mock", tree, error: null, isStopped: false, isBusy: false };
    const view = { surface: surface.get(), row: selected };
    const isAboutRow = view.surface === "inspector";
    if (!isAboutRow) panel.set({ ver: 0, view, row: null, plugins: [] });
    else panel.set(pinned ? { ver: 0, view, row: pinned, plugins: [plugin] } : null);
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
    (at: number, id: number): Step =>
    () => {
      ids.splice(at, 0, id);
      return remove(id);
    };

  const remove =
    (id: number): Step =>
    () => {
      const at = ids.indexOf(id);
      ids.splice(at, 1);
      if (selection.get() === id) selection.select(null);
      return insert(at, id);
    };

  function edit(step: Step) {
    undo.push(step());
    redo = [];
  }

  function replay(from: Step[], to: Step[]) {
    const step = from.pop();
    if (step) to.push(step());
  }

  const slots = createSlots((key, value) =>
    request(() => {
      const target = slotTarget(key);
      if (target.type === "text" && value === "") throw new Error("台詞が空です");
      const field = target.type === "text" ? "text" : target.slot.split(":")[0]!;
      const id = target.type === "text" ? target.row : target.view.row!;
      edit(replace({ ...line(id), [field]: value ?? undefined }));
    }),
  );

  refresh();

  const workspace: Workspace = {
    at: { projectId: "mock", scriptId: "mock" },
    rows,
    selection,
    surface,
    panel,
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
    look(next) {
      surface.set(next);
      void arrive().then(refresh);
    },
    act: ({ row: id }) =>
      void request(() => edit(replace({ ...line(id!), pitch: undefined, speed: undefined }))),
    insert: (after, kind) =>
      void request(() => {
        const id = ROW_COUNT + lines.size + 1;
        lines.set(id, { id, kind, text: "" });
        edit(insert(after === null ? ids.length : ids.indexOf(after) + 1, id));
      }),
    remove: (id) => void request(() => edit(remove(id))),
    undo: () => void request(() => replay(undo, redo)),
    redo: () => void request(() => replay(redo, undo)),
    artifact: async () => {
      throw new Error("模擬データに音声はありません");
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

import {
  createDraft,
  createMoves,
  createPicks,
  createSelection,
  createValue,
  neighbour,
  textSlot,
  TOP,
  type Holder,
  type Jump,
  type Kind,
  type Workspace,
} from "@viiiv/client";
import { everywhere, textOf, type Text } from "@viiiv/i18n";
import { setStringAsync } from "expo-clipboard";

import { tracer } from "./trace";

export const ROW_HEIGHT = 56;
const NOTICE_MS = 3_000;

// What a press on a row means.
export type Mode = "write" | "pick" | "move";

type List = {
  scrollToOffset: (to: { offset: number; animated: boolean }) => void;
  scrollToEnd: (how: { animated: boolean }) => void;
};

// All that a person does to the rows of one open Script. It stays the same, so no row renders again because of it.
export function createEditing(workspace: Workspace) {
  const { rows, slots, selection } = workspace;
  const mode = createValue<Mode>("write");
  const picks = createPicks();
  const draft = createDraft();
  const moves = createMoves();
  const moving = createValue<readonly number[]>([]);
  // The row that the moved ones go below.
  const target = createSelection();
  const notice = createValue<Text>("");
  // What to mark in the texts.
  const wanted = createValue("");
  let list: List | null = null;
  const viewport = { top: 0, height: 0 };
  let silence: ReturnType<typeof setTimeout> | undefined;

  function tell(text: Text) {
    clearTimeout(silence);
    notice.set(text);
    silence = setTimeout(() => notice.set(""), NOTICE_MS);
  }

  // The text that is being typed goes ahead of what is done to its row.
  const settle = (ids: readonly number[]) => ids.forEach((id) => void slots.commit(textSlot(id)));

  function select(id: number | null) {
    const previous = selection.get();
    if (previous === id) return;
    tracer?.frame("select");
    if (previous !== null) settle([previous]);
    if (id !== null) draft.hasFocus.set(false);
    workspace.select(id);
  }

  const isVisible = (index: number) =>
    index * ROW_HEIGHT >= viewport.top &&
    (index + 1) * ROW_HEIGHT <= viewport.top + viewport.height;

  function reveal(index: number) {
    if (index < 0 || isVisible(index)) return;
    const offset = Math.max(0, index * ROW_HEIGHT - Math.max(0, viewport.height - ROW_HEIGHT) / 2);
    list?.scrollToOffset({ offset, animated: false });
  }

  function indexOf(id: number | null) {
    const { start, ids } = rows.view();
    const at = id === null ? -1 : ids.indexOf(id);
    return at < 0 ? -1 : start + at;
  }

  // The list has the new row after the next render.
  const revealDraft = () =>
    requestAnimationFrame(() => {
      if (draft.after.get() === null) list?.scrollToEnd({ animated: false });
      else reveal(Math.max(0, draft.index() ?? 0));
    });

  function writeAt(after: number | null, kind: Kind) {
    draft.move(after, rows.view());
    draft.kind.set(kind);
    draft.hasFocus.set(true);
    select(null);
    revealDraft();
  }

  // The row above, `TOP` before the first one, or undefined if it is not loaded.
  function before(id: number) {
    const { start, ids } = rows.view();
    const at = ids.indexOf(id);
    return at === 0 && start === 0 ? TOP : ids[at - 1];
  }

  function stopPicking() {
    picks.clear();
    mode.set("write");
  }

  function stopMoving() {
    moves.set([]);
    moving.set([]);
    target.select(null);
    mode.set(picks.all().length > 0 ? "pick" : "write");
  }

  const moveHolder: Holder = {
    all: () => [...moving.get(), ...(target.get() === null ? [] : [target.get()!])],
    subscribe(listener) {
      const stops = [moving.subscribe(listener), target.subscribe(listener)];
      return () => stops.forEach((stop) => stop());
    },
    leave(gone) {
      if (target.get() !== null && gone.has(target.get()!)) target.select(null);
      const left = moving.get().filter((id) => !gone.has(id));
      if (left.length === moving.get().length) return;
      if (left.length === 0) return stopMoving();
      moving.set(left);
      moves.set(left);
    },
  };

  const actions = {
    select,
    writeBelow: (id: number, kind: Kind) => writeAt(id, kind),
    writeAbove(id: number, kind: Kind) {
      const after = before(id);
      if (after !== undefined) writeAt(after, kind);
    },
    writeAtStart: () => writeAt(TOP, draft.kind.get()),
    writeAtEnd: () => writeAt(null, draft.kind.get()),
    startPicking() {
      select(null);
      mode.set("pick");
    },
    stopPicking,
    startMoving(ids: readonly number[]) {
      settle(ids);
      moving.set(ids);
      moves.set(ids);
      mode.set("move");
    },
    stopMoving,
    async moveTo(after: number | null) {
      const ids = moving.get();
      // They stay marked until they have moved. If they are refused, the person can choose another place.
      if (!(await workspace.move(ids, after))) return;
      if (moving.get() === ids) stopMoving();
    },
    async shift(ids: readonly number[], by: -1 | 1) {
      const after = neighbour(rows.view(), ids, by);
      if (after === null) return;
      settle(ids);
      await workspace.move(ids, after);
    },
    async copy(ids: readonly number[]) {
      const texts = await workspace.texts(ids);
      if (!texts) return;
      try {
        await setStringAsync(texts.join("\n"));
        tell(everywhere((t) => t.copied));
      } catch (reason) {
        tell(textOf(reason));
      }
    },
    async duplicate(ids: readonly number[]) {
      settle(ids);
      await workspace.duplicate(ids);
    },
    async merge(ids: readonly number[]) {
      settle(ids);
      if (await workspace.merge(ids)) stopPicking();
    },
    async remove(ids: readonly number[]) {
      if (!(await workspace.remove(ids))) return;
      picks.leave(new Set(ids));
      if (mode.get() === "pick" && picks.all().length === 0) stopPicking();
    },
  };

  // Whether the next row that is written goes below this one.
  const isPlace = (id: number) =>
    draft.after.get() === id && mode.get() === "write" && selection.get() === null;

  function watchPlace(listener: () => void) {
    const stops = [
      draft.after.subscribe(listener),
      mode.subscribe(listener),
      selection.subscribe(listener),
    ];
    return () => stops.forEach((stop) => stop());
  }

  const jump: Jump = ({ index, id }) => {
    reveal(index);
    if (mode.get() === "write") select(id);
    if (mode.get() === "move") target.select(id);
  };

  return {
    workspace,
    mode,
    picks,
    draft,
    moves,
    moving,
    target,
    notice,
    tell,
    wanted,
    actions,
    jump,
    isPlace,
    watchPlace,
    revealDraft,
    attach(shown: List | null) {
      list = shown;
    },
    scroll(top: number) {
      viewport.top = top;
    },
    press(id: number) {
      if (mode.get() === "pick") picks.press(id, { shiftKey: false }, rows.view().ids);
      else if (mode.get() === "move") target.select(id);
      else select(id);
    },
    // Starts to pick, and reaches from the last one that was picked.
    hold(id: number) {
      if (mode.get() === "move") return;
      const isPicking = mode.get() === "pick";
      if (!isPicking) actions.startPicking();
      picks.press(id, { shiftKey: isPicking }, rows.view().ids);
    },
    // The form and the keyboard take room from the list, but never hide the row that they are about.
    resize(height: number) {
      const index = indexOf(selection.get());
      const wasVisible = index >= 0 && isVisible(index);
      viewport.height = height;
      if (wasVisible) reveal(index);
    },
    // Hears what is gone until the returned function is called.
    follow() {
      const stops = [draft, picks, moveHolder].map((holder) => workspace.hold(holder));
      return () => {
        clearTimeout(silence);
        stops.forEach((stop) => stop());
      };
    },
  };
}

export type Editing = ReturnType<typeof createEditing>;

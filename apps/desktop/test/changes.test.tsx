// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { mergeTrees, MixedSlots } from "@viiiv/client";
import { buildTree, createSlots, type SlotValue, type UiNode } from "@viiiv/ui-tree";
import { act, type ReactNode } from "react";
import { createRoot } from "react-dom/client";
import { beforeAll, expect, test, vi } from "vitest";

import { TreeView } from "../src/plugin/TreeView";
import { ScriptsScreen } from "../src/screens/ScriptsScreen";

beforeAll(() => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
});

function mount() {
  const container = document.body.appendChild(document.createElement("div"));
  const root = createRoot(container);
  const show = (node: ReactNode) => act(async () => root.render(node));
  return { container, show };
}

const options = ["a", "b", "c"].map((value) => ({ value, label: value }));
const treeOf = (speaker: string): UiNode[] => [
  { id: "root", parent: null, kind: "stack", direction: "row" },
  {
    id: "speaker",
    parent: "root",
    kind: "toggle-group",
    slot: "speaker",
    label: "Speaker",
    values: [speaker],
    options,
    isMultiple: false,
  },
];

test("a speaker for lines that differ replaces the one that was sent before", async () => {
  const { container, show } = mount();
  const sent: SlotValue[] = [];
  const gate = Promise.withResolvers<void>();
  const slots = createSlots(async (_, value) => {
    sent.push(value);
    await gate.promise;
  });
  const { nodes, mixed } = mergeTrees([treeOf("a"), treeOf("b")])!;
  await show(
    <MixedSlots value={mixed}>
      <TreeView act={() => {}} play={() => {}} slots={slots} tree={buildTree(nodes)} />
    </MixedSlots>,
  );
  const button = (label: string) =>
    [...container.querySelectorAll("button")].find((found) => found.textContent === label)!;
  const pressed = () => options.map(({ label }) => button(label).ariaPressed);
  expect(pressed()).toEqual(["true", "true", "false"]);

  await act(async () => button("a").click());
  expect(pressed()).toEqual(["true", "false", "false"]);
  // While the first one is on its way.
  await act(async () => button("b").click());
  expect(slots.get("speaker")?.value).toEqual(["b"]);
  await act(async () => gate.reject(new Error("refused")));
  expect(container.querySelector("[role=alert]")!.textContent).toContain("refused");
  await act(async () => button("c").click());
  expect(sent.every((value) => Array.isArray(value) && value.length === 1)).toBe(true);
  expect(sent.at(-1)).toEqual(["c"]);
});

test("the Scripts are read once for a query that is typed quickly", async () => {
  const { container, show } = mount();
  const client = new QueryClient();
  const describe = vi.fn<(query: string) => Promise<never[]>>(async () => []);
  const type = (query: string) =>
    show(
      <QueryClientProvider client={client}>
        <ScriptsScreen
          create={undefined}
          describe={describe}
          open={() => {}}
          project="default"
          query={query}
          scripts={["one"]}
          workspace={null}
        />
      </QueryClientProvider>,
    );
  for (const query of ["", "h", "he", "hel"]) await type(query);
  await vi.waitFor(async () => {
    // What the timer changes is rendered only at the end of an act.
    await act(() => new Promise((resolve) => setTimeout(resolve, 20)));
    expect(describe).toHaveBeenCalledTimes(2);
  });
  expect(describe.mock.calls).toEqual([[""], ["hel"]]);
  expect(container.textContent).toContain("Nothing found");
});

test("the names of the Scripts stay while the Host cannot tell more", async () => {
  const { container, show } = mount();
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  await show(
    <QueryClientProvider client={client}>
      <ScriptsScreen
        create={undefined}
        describe={() => Promise.reject(new Error("not connected"))}
        open={() => {}}
        project="default"
        query="on"
        scripts={["one", "two"]}
        workspace={null}
      />
    </QueryClientProvider>,
  );
  await vi.waitFor(async () => {
    await act(() => new Promise((resolve) => setTimeout(resolve, 20)));
    expect(container.querySelector("[role=alert]")!.textContent).toContain("not connected");
  });
  expect(container.querySelector("tbody")!.textContent).toContain("one");
  expect(container.querySelector("tbody")!.textContent).not.toContain("two");
});

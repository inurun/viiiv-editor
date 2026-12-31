// @vitest-environment jsdom
import { createSlots } from "@viiiv/ui-tree";
import { act } from "react";
import { createRoot } from "react-dom/client";
import { expect, test, vi } from "vitest";

import { Select } from "../src/Select";

test("one of many voices is found by its name and sent once", async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  const send = vi.fn(async () => {});
  const options = Array.from({ length: 60 }, (_, at) => ({ value: `${at}`, label: `Voice ${at}` }));
  const node = {
    id: "a",
    parent: null,
    kind: "select",
    slot: "style",
    value: "3",
    options,
  } as const;
  const container = document.body.appendChild(document.createElement("div"));
  const buttons = () => [...container.querySelectorAll("button")];
  const click = (label: string) =>
    act(async () =>
      buttons()
        .find(({ textContent }) => textContent === label)!
        .click(),
    );
  await act(async () =>
    createRoot(container).render(
      <Select node={{ ...node, options }} none="None" slots={createSlots(send)} />,
    ),
  );
  expect(buttons().map(({ textContent }) => textContent)).toEqual(["Voice 3 ▾"]);

  await click("Voice 3 ▾");
  const input = container.querySelector("input")!;
  const setValue = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!;
  await act(async () => {
    setValue.call(input, "voice 42");
    input.dispatchEvent(new Event("input", { bubbles: true }));
  });
  expect(container.textContent).not.toContain("Voice 41");
  await click("Voice 42");
  expect(send.mock.calls).toEqual([["style", "42"]]);
  expect(container.querySelector("input")).toBeNull();
});

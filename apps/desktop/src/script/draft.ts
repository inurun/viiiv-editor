import { createValue, type Kind } from "@viiiv/client";

// The line that is being written and is not in the Script yet. It outlives the rows around it.
export function createDraft() {
  return {
    text: createValue(""),
    kind: createValue<Kind>("line"),
    // The row that it follows. Null at the end of the Script.
    after: createValue<number | null>(null),
    // Whether a person was in the form when it left the loaded rows.
    hasFocus: createValue(false),
  };
}

export type Draft = ReturnType<typeof createDraft>;

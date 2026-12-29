import { usePanel, useValue, type Workspace } from "@viiiv/client";
import { toggled, type UiNode } from "@viiiv/ui-tree";

import { Toggles } from "../ui/ToggleGroup";
import { shorten } from "../plugin/TreeView";
import type { Draft } from "./draft";

const isGroup = (node: UiNode) => node.kind === "toggle-group";

// Who will speak the next line. The line before it tells who can, and speaks unless a person says otherwise.
export function DraftSpeakers({
  draft,
  model,
  speakers,
  workspace,
}: {
  draft: Draft;
  model: number | undefined;
  speakers: readonly string[];
  workspace: Workspace;
}) {
  const panel = usePanel(workspace.panels, "line-form", model ?? null);
  const voice = useValue(draft.voice);
  return panel?.plugins
    .filter(({ plugin }) => speakers.includes(plugin))
    .flatMap(({ plugin, tree }) =>
      (tree ?? []).filter(isGroup).map((node) => {
        const isIts = voice?.plugin === plugin && voice.slot === node.slot;
        const values = isIts ? ((voice.value as readonly string[] | null) ?? []) : node.values;
        return (
          <Toggles
            key={`${plugin} ${node.slot}`}
            label={node.label}
            onPress={(pressed) => {
              const value = toggled(node, values, pressed);
              const isDefault = JSON.stringify(value ?? []) === JSON.stringify(node.values);
              draft.voice.set(isDefault ? null : { plugin, slot: node.slot, value });
            }}
            options={node.options.map(shorten)}
            values={values}
          />
        );
      }),
    );
}

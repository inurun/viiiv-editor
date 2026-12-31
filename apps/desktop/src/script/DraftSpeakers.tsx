import { useNextSpeakers, type Draft, type Workspace } from "@viiiv/client";

import { shorten } from "../plugin/TreeView";
import { Toggles } from "../ui/ToggleGroup";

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
  return useNextSpeakers(workspace, draft, model, speakers).map(({ key, node, values, press }) => (
    <Toggles
      key={key}
      label={node.label}
      onPress={press}
      options={node.options.map(shorten)}
      values={values}
    />
  ));
}

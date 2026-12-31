import type { UiNode } from "@viiiv/ui-tree";

import { pluginSlot, type Panel } from "./panel.ts";
import type { Workspace } from "./workspace.ts";

export const PICKER = { surface: "speaker-picker", row: null } as const;

const ADD = "add";
const NAME = "name:";
const VOICE = "voice:";

export type Cast = { plugin: string; speakers: readonly { value: string; label: string }[] };

export type Voice = { plugin: string; value: string; name: string };

export type NewSpeaker = { id: string; name: string; voices?: Record<string, string> };

// Not every device has `crypto`, so each app brings its own UUID.
export const speakerId = (uuid: string) => `p${uuid.slice(0, 8)}`;

// `Speaker A` and `Speaker B` differ in the last letter.
export const initialOf = (name: string) => /\s(\S)$/.exec(name)?.[1] ?? Array.from(name)[0] ?? "";

// The speakers of the Script and the plugin that keeps them.
export function castIn(panel: Panel | null): Cast | null {
  for (const { plugin, tree } of panel?.plugins ?? []) {
    if (!tree?.some((node) => node.kind === "button" && node.action === ADD)) continue;
    const speakers = tree.flatMap((node) =>
      node.kind === "text-field" && node.slot.startsWith(NAME)
        ? [{ value: node.slot.slice(NAME.length), label: node.value }]
        : [],
    );
    return { plugin, speakers };
  }
  return null;
}

const isVoice = (node: UiNode) => node.kind === "text" && node.id.startsWith(VOICE);

export const voicesIn = (plugin: string, tree: readonly UiNode[] | null): Voice[] =>
  (tree ?? []).flatMap((node) =>
    node.kind === "text" && isVoice(node)
      ? [{ plugin, value: node.id.slice(VOICE.length), name: node.text }]
      : [],
  );

export const withoutVoices = (tree: readonly UiNode[]) => tree.filter((node) => !isVoice(node));

// Throws why the plugin refused.
export async function addSpeakers(
  { slots }: Workspace,
  plugin: string,
  speakers: readonly NewSpeaker[],
) {
  const key = pluginSlot(PICKER, plugin, ADD);
  slots.input(
    key,
    speakers.map((speaker) => JSON.stringify(speaker)),
  );
  await slots.commit(key);
  const slot = slots.get(key);
  if (slot?.state !== "rejected") return;
  slots.discard(key);
  throw slot.reason;
}

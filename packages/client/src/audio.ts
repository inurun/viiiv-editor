import { useWords } from "@viiiv/i18n";
import type { UiNode } from "@viiiv/ui-tree";
import { useEffect, useRef } from "react";

// A sound that is made much later, such as together with others, does not play by itself.
const PATIENCE_MS = 60_000;

// Plays an artifact, or lets the plugin make it first and plays it once it is there.
export function useAudio(
  node: Extract<UiNode, { kind: "audio" }>,
  act: (action: string) => void,
  play: (artifact: string) => void,
) {
  const t = useWords();
  // When it was asked for. The artifact gets its name only as it is made.
  const askedAt = useRef<number | null>(null);

  useEffect(() => {
    if (!node.isReady || askedAt.current === null) return;
    const isAwaited = Date.now() - askedAt.current < PATIENCE_MS;
    askedAt.current = null;
    if (isAwaited) play(node.artifact);
  }, [node.artifact, node.isReady, play]);

  function press() {
    if (node.isReady) {
      play(node.artifact);
      return;
    }
    askedAt.current = Date.now();
    act(node.action);
  }

  return { label: node.isReady ? node.label : t.plugin.makeAndPlay(node.label), press };
}

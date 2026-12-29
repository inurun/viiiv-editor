import type { UiNode } from "@viiiv/ui-tree";
import { useEffect, useRef } from "react";

// Plays an artifact, or lets the plugin make it first and plays it once it is there.
export function useAudio(
  node: Extract<UiNode, { kind: "audio" }>,
  act: (action: string) => void,
  play: (artifact: string) => void,
) {
  const awaited = useRef<string | null>(null);

  useEffect(() => {
    if (!node.isReady || awaited.current !== node.artifact) return;
    awaited.current = null;
    play(node.artifact);
  }, [node.artifact, node.isReady, play]);

  function press() {
    if (node.isReady) {
      play(node.artifact);
      return;
    }
    awaited.current = node.artifact;
    act(node.action);
  }

  return { label: node.isReady ? node.label : `Make and ${node.label.toLowerCase()}`, press };
}

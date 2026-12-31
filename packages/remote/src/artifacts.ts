import type { ScriptKey } from "@viiiv/client";
import { everywhere, type Text } from "@viiiv/i18n";

const HEADER_BYTES = 8;
// Enough to fill a slow connection without holding up edits.
const PARALLEL_PARTS = 4;

type What =
  | { type: "artifact"; at: ScriptKey; plugin: string; path: string }
  | { type: "asset"; project: string; path: string };
type Part = { total: number; bytes: Uint8Array };
type Waiting = { resolve: (part: Part) => void; reject: (reason: Text) => void };

// Artifacts come in parts that the device asks for, so edits can go in between.
export function createArtifacts(send: (message: unknown) => void) {
  const waiting = new Map<number, Waiting>();
  let lastId = 0;

  const part = (what: What, offset: number) =>
    new Promise<Part>((resolve, reject) => {
      const id = ++lastId;
      waiting.set(id, { resolve, reject });
      send({ ...what, id, offset });
    });

  function take(id: number) {
    const found = waiting.get(id);
    waiting.delete(id);
    return found;
  }

  async function load(what: What) {
    const first = await part(what, 0);
    const size = first.bytes.length;
    const whole = new Uint8Array(first.total);
    whole.set(first.bytes);
    let next = size;
    async function loadRest() {
      while (next < whole.length) {
        const offset = next;
        next += size;
        // Each lane asks again only after its last part has arrived.
        // oxlint-disable-next-line no-await-in-loop
        const { total, bytes } = await part(what, offset);
        if (total !== whole.length || bytes.length !== Math.min(size, total - offset)) {
          throw everywhere((t) => t.remote.changedMeanwhile);
        }
        whole.set(bytes, offset);
      }
    }
    if (size > 0) await Promise.all(Array.from({ length: PARALLEL_PARTS }, loadRest));
    return whole;
  }

  return {
    load: (at: ScriptKey, plugin: string, path: string) =>
      load({ type: "artifact", at, plugin, path }),
    loadAsset: (project: string, path: string) => load({ type: "asset", project, path }),
    receive(message: Uint8Array) {
      const view = new DataView(message.buffer, message.byteOffset, message.byteLength);
      const bytes = message.subarray(HEADER_BYTES);
      take(view.getUint32(0))?.resolve({ total: view.getUint32(4), bytes });
    },
    fail: (id: number, reason: Text) => take(id)?.reject(reason),
    failAll(reason: Text) {
      for (const id of waiting.keys()) take(id)?.reject(reason);
    },
  };
}

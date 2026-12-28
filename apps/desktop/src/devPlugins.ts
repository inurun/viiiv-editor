import type { Capability, Row } from "@viiiv/client";
import type { SlotValue, UiNode } from "@viiiv/ui-tree";

const SAMPLE_RATE = 8_000;
const MORA_SECONDS = 0.15;
const ENGINE = "http://127.0.0.1:50021";
const SPEAKERS = ["ナレーション", "話者 A", "話者 B", "話者 C"];
const STYLES = [
  { value: "1", label: "開発用の声（低い）", base: 4.6 },
  { value: "2", label: "開発用の声（高い）", base: 5.4 },
];

// Each value belongs to one plugin, as ext does.
export type DevRow = Row & { ext: Partial<Record<string, unknown>> };

type Voice = { style: string; text?: string; pitch?: number[] };

type Reply = { ext?: unknown; job?: () => { ext?: unknown } };

export type DevPlugin = {
  capabilities: Capability[];
  render: (row: DevRow) => UiNode[];
  act: (row: DevRow, action: string) => Reply;
  setSlot: (row: DevRow, slot: string, value: SlotValue) => Reply;
};

export const artifacts = new Map<string, ArrayBuffer>();
let hasSpeakers = false;

const stack = (id: string, parent: string | null, direction: "row" | "column"): UiNode => ({
  id,
  parent,
  kind: "stack",
  direction,
});
const button = (action: string, parent: string, label: string): UiNode => ({
  id: action,
  parent,
  kind: "button",
  label,
  action,
});

export const speaker: DevPlugin = {
  capabilities: [],
  render({ kind, ext }) {
    const root = stack("root", null, "row");
    if (kind === "section") return [root];
    const assigned = ext["viiiv.plain-speaker"] as string | undefined;
    const others = SPEAKERS.filter((name) => name !== assigned);
    return [
      root,
      { id: "assigned", parent: "root", kind: "text", text: assigned ?? "話者なし" },
      ...others.map((name) => button(name, "root", name)),
      ...(assigned ? [button("clear", "root", "解除")] : []),
    ];
  },
  act: (_, action) => ({ ext: action === "clear" ? undefined : action }),
  setSlot: () => ({}),
};

function original({ style, text = "" }: Voice) {
  const base = STYLES.find(({ value }) => value === style)?.base ?? 5;
  return Array.from(text).map((mora) => base + ((mora.codePointAt(0) ?? 0) % 7) / 10);
}

const artifactOf = (voice: Voice) => `${encodeURIComponent(JSON.stringify(voice))}.wav`;

function synthesize(pitches: readonly number[]) {
  const perMora = SAMPLE_RATE * MORA_SECONDS;
  const samples = pitches.length * perMora;
  const wav = new DataView(new ArrayBuffer(44 + samples * 2));
  const words = [
    [0, 0x52494646],
    [8, 0x57415645],
    [12, 0x666d7420],
    [36, 0x64617461],
  ] as const;
  for (const [at, word] of words) wav.setUint32(at, word);
  wav.setUint32(4, 36 + samples * 2, true);
  wav.setUint32(16, 16, true);
  wav.setUint16(20, 1, true);
  wav.setUint16(22, 1, true);
  wav.setUint32(24, SAMPLE_RATE, true);
  wav.setUint32(28, SAMPLE_RATE * 2, true);
  wav.setUint16(32, 2, true);
  wav.setUint16(34, 16, true);
  wav.setUint32(40, samples * 2, true);
  let phase = 0;
  for (let at = 0; at < samples; at++) {
    phase += (2 * Math.PI * Math.exp(pitches[Math.floor(at / perMora)]!)) / SAMPLE_RATE;
    wav.setInt16(44 + at * 2, Math.sin(phase) * 6_000, true);
  }
  return wav.buffer;
}

export const voicevox: DevPlugin = {
  capabilities: [
    {
      "connect-http": {
        name: "engine",
        origin: ENGINE,
        routes: [
          { method: "GET", path: "/speakers" },
          { method: "POST", path: "/audio_query" },
          { method: "POST", path: "/synthesis" },
        ],
      },
    },
  ],
  render({ kind, text, ext }) {
    const root = stack("root", null, "column");
    if (kind === "section") return [root];
    const voice = ext["viiiv.voicevox"] as Voice | undefined;
    const nodes = [root, stack("voice", "root", "row")];
    if (hasSpeakers) {
      const options = STYLES.map(({ value, label }) => ({ value, label }));
      nodes.push({
        id: "style",
        parent: "voice",
        kind: "select",
        slot: "style",
        value: voice?.style ?? null,
        options,
      });
    }
    const list = hasSpeakers ? "話者一覧を更新" : "話者一覧を取得";
    nodes.push(button("speakers", "voice", list));
    if (!voice || text === "") return nodes;
    if (voice.text !== text) return [...nodes, button("read", "root", "読みを取得")];
    const artifact = artifactOf(voice);
    nodes.push(
      {
        id: "pitch",
        parent: "root",
        kind: "canvas",
        slot: "pitch",
        values: voice.pitch ?? original(voice),
        fallback: original(voice),
        labels: Array.from(text),
        min: 3,
        max: 6.5,
      },
      stack("controls", "root", "row"),
      {
        id: "audio",
        parent: "controls",
        kind: "audio",
        label: "再生",
        artifact,
        action: "synthesize",
        isReady: artifacts.has(artifact),
      },
    );
    if (voice.pitch) nodes.push(button("reset", "controls", "抑揚を戻す"));
    return nodes;
  },
  act(row, action) {
    const voice = row.ext["viiiv.voicevox"] as Voice | undefined;
    if (action === "speakers") {
      return {
        job() {
          hasSpeakers = true;
          return {};
        },
      };
    }
    if (!voice) throw "話者を選んでください";
    if (action === "read") return { job: () => ({ ext: { style: voice.style, text: row.text } }) };
    if (action === "reset") return { ext: { style: voice.style, text: voice.text } };
    return {
      job() {
        artifacts.set(artifactOf(voice), synthesize(voice.pitch ?? original(voice)));
        return {};
      },
    };
  },
  setSlot(row, slot, value) {
    if (slot === "pitch") {
      const voice = row.ext["viiiv.voicevox"] as Voice;
      return { ext: { ...voice, pitch: (value as number[] | null) ?? undefined } };
    }
    if (value === null) return { ext: undefined };
    const style = value as string;
    return { ext: { style }, job: () => ({ ext: { style, text: row.text } }) };
  },
};

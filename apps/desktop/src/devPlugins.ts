import type { Capability, Row, Surface, Time } from "@viiiv/client";
import type { SlotValue, UiNode } from "@viiiv/ui-tree";

const SAMPLE_RATE = 8_000;
const MORA_SECONDS = 0.15;
const ENGINE = "http://127.0.0.1:50021";
const SPEAKERS = ["ナレーション", "話者 A", "話者 B", "話者 C"];
const STYLES = [
  { value: "1", label: "開発用の声（低い）", base: 4.6 },
  { value: "2", label: "開発用の声（高い）", base: 5.4 },
];

// Each value belongs to one plugin, as ext does. The Script itself is the row 0.
export type DevRow = Row & { ext: Partial<Record<string, unknown>> };

type Voice = { style: string; text?: string; pitch?: number[] };

type Reply = { ext?: unknown; time?: { row: number; time: Time }; job?: () => { ext?: unknown } };

export type DevPlugin = {
  capabilities: Capability[];
  surfaces: Surface[];
  // `rows` are those of the Script.
  render: (row: DevRow, rows: readonly DevRow[]) => UiNode[];
  act: (row: DevRow, action: string, rows: readonly DevRow[]) => Reply;
  setSlot: (row: DevRow, slot: string, value: SlotValue, rows: readonly DevRow[]) => Reply;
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
  surfaces: ["inspector"],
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
  surfaces: ["inspector"],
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

const field = (slot: string, parent: string, label: string, value: string): UiNode => ({
  id: slot,
  parent,
  kind: "text-field",
  slot,
  label,
  value,
  placeholder: "秒",
  isMultiline: false,
});

const seconds = (ms: number | undefined) => (ms === undefined ? "" : String(ms / 1_000));

export const timeline: DevPlugin = {
  capabilities: [],
  surfaces: ["bottom-panel"],
  render: (_, rows) => [
    stack("root", null, "column"),
    ...rows
      .filter(({ kind }) => kind === "line")
      .slice(0, 50)
      .flatMap(({ id, text, time }) => [
        stack(`row:${id}`, "root", "row"),
        { id: `text:${id}`, parent: `row:${id}`, kind: "text", text } as const,
        field(`startMs:${id}`, `row:${id}`, "始まり", seconds(time?.startMs)),
        field(`endMs:${id}`, `row:${id}`, "終わり", seconds(time?.endMs)),
      ]),
  ],
  act: () => ({}),
  setSlot(_, slot, value, rows) {
    const [end, id] = slot.split(":") as ["startMs" | "endMs", string];
    const { [end]: _old, ...time } =
      rows.find((row) => row.id === Number(id))?.time ?? ({} as Time);
    const ms = Math.round(Number(value) * 1_000);
    if (Number.isNaN(ms)) throw "時刻は秒で入力してください";
    const next: Time = value ? { ...time, [end]: ms } : time;
    if ((next.endMs ?? Infinity) < (next.startMs ?? 0)) throw "終わりが始まりより前になります";
    return { time: { row: Number(id), time: next } };
  },
};

type Subtitle = { format: string; skip: boolean; draft?: string };

export const subtitle: DevPlugin = {
  capabilities: [],
  surfaces: ["export-target"],
  render({ ext }) {
    const { format, skip, draft } = subtitleOf(ext);
    return [
      stack("root", null, "column"),
      {
        id: "format",
        parent: "root",
        kind: "toggle-group",
        slot: "format",
        label: "形式",
        values: [format],
        options: ["SRT", "VTT"].map((label) => ({ value: label.toLowerCase(), label })),
        isMultiple: false,
      },
      {
        id: "skip",
        parent: "root",
        kind: "switch",
        slot: "skip",
        label: "時刻のない行を飛ばす",
        value: skip,
      },
      button("export", "root", "書き出す"),
      {
        id: "paste",
        parent: "root",
        kind: "text-field",
        slot: "paste",
        label: "SRT / VTT の取り込み",
        value: draft ?? "",
        placeholder: "字幕ファイルの中身を貼り付ける",
        isMultiline: true,
      },
    ];
  },
  act: () => {
    throw "開発用の Host はファイルを書き出しません";
  },
  setSlot({ ext }, slot, value) {
    const options = subtitleOf(ext);
    if (slot === "format") {
      return value === null ? {} : { ext: { ...options, format: (value as string[])[0] } };
    }
    return { ext: { ...options, [slot === "skip" ? "skip" : "draft"]: value } };
  },
};

const subtitleOf = (ext: DevRow["ext"]) =>
  (ext["viiiv.subtitle"] as Subtitle | undefined) ?? { format: "srt", skip: false };

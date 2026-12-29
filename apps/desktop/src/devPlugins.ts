import { SURFACES, type Capability, type Row, type Surface, type Time } from "@viiiv/client";
import type { SlotValue, UiNode } from "@viiiv/ui-tree";

const NO_FILES = "The development Host writes no files";
const SAMPLE_RATE = 8_000;
const MORA_SECONDS = 0.15;
const ENGINE = "http://127.0.0.1:50021";
const SPEAKERS = ["Narration", "Speaker A", "Speaker B", "Speaker C"];
const STYLES = [
  { value: "1", label: "Test voice (low)", base: 4.6 },
  { value: "2", label: "Test voice (high)", base: 5.4 },
];

// Each value belongs to one plugin, as ext does. The Script itself is the row 0.
export type DevRow = Row & { ext: Partial<Record<string, unknown>> };

type Voice = { style: string; text?: string; pitch?: number[] };

type Ext = DevRow["ext"];

type Reply = {
  ext?: unknown;
  settings?: Ext;
  insert?: string[];
  time?: { row: number; time: Time };
  job?: () => { ext?: unknown };
};

// `rows` and `settings` are those of the Script.
type Scene = { surface: Surface; rows: readonly DevRow[]; settings: Ext };

export type DevPlugin = {
  capabilities: Capability[];
  surfaces: Surface[];
  render: (row: DevRow, scene: Scene) => UiNode[];
  act: (row: DevRow, action: string, scene: Scene) => Reply;
  setSlot: (row: DevRow, slot: string, value: SlotValue, scene: Scene) => Reply;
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

const field = (
  slot: string,
  parent: string,
  label: string,
  value: string,
  placeholder: string,
  isMultiline = false,
): UiNode => ({
  id: slot,
  parent,
  kind: "text-field",
  slot,
  label,
  value,
  placeholder,
  isMultiline,
});

const caption = (id: string, parent: string, shown: string): UiNode => ({
  id,
  parent,
  kind: "text",
  text: shown,
});

export const SPEAKER = "viiiv.plain-speaker";
const castOf = (settings: Ext) => (settings[SPEAKER] as string[] | undefined) ?? SPEAKERS;

export const speaker: DevPlugin = {
  capabilities: [],
  surfaces: ["speaker-picker", "line-form", "line-row", "inspector"],
  render({ kind, ext }, { surface, settings }) {
    const cast = castOf(settings);
    if (surface === "speaker-picker") {
      return [
        stack("root", null, "column"),
        ...cast.flatMap((name, at) => [
          stack(`speaker:${at}`, "root", "row"),
          field(`name:${at}`, `speaker:${at}`, "Speaker name", name, "Name"),
          button(`remove:${at}`, `speaker:${at}`, "Remove"),
        ]),
        button("add", "root", "Add speaker"),
      ];
    }
    const root = stack("root", null, "row");
    if (kind === "section") return [root];
    const assigned = ext[SPEAKER] as string | undefined;
    if (surface === "line-row") {
      return assigned ? [root, caption("assigned", "root", assigned)] : [root];
    }
    return [
      root,
      {
        id: "speaker",
        parent: "root",
        kind: "toggle-group",
        slot: "speaker",
        label: "Speaker",
        values: cast.filter((name) => name === assigned),
        options: cast.map((name) => ({ value: name, label: name })),
        isMultiple: false,
      },
    ];
  },
  act(_, action, { settings }) {
    const cast = castOf(settings);
    if (action === "add") return { ext: [...cast, `Speaker ${cast.length + 1}`] };
    return { ext: cast.filter((_name, at) => action !== `remove:${at}`) };
  },
  setSlot(_, slot, value, { settings }) {
    if (slot === "speaker") return { ext: (value as string[] | null)?.[0] };
    if (typeof value !== "string" || value.trim() === "") throw "Enter a name";
    return { ext: castOf(settings).map((name, at) => (slot === `name:${at}` ? value : name)) };
  },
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
  surfaces: ["line-row", "inspector"],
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
  render({ kind, text: line, ext }, { surface }) {
    const root = stack("root", null, "column");
    if (kind === "section") return [root];
    const voice = ext["viiiv.voicevox"] as Voice | undefined;
    const audio = (artifact: string, parent: string): UiNode => ({
      id: "audio",
      parent,
      kind: "audio",
      label: "Play",
      artifact,
      action: voice?.text === line ? "synthesize" : "read",
      isReady: artifacts.has(artifact),
    });
    if (surface === "line-row") {
      if (!voice || line === "") return [root];
      return [root, audio(voice.text === line ? artifactOf(voice) : "unread", "root")];
    }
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
    const list = hasSpeakers ? "Refresh voices" : "Load voices";
    nodes.push(button("speakers", "voice", list));
    if (!voice || line === "") return nodes;
    if (voice.text !== line) return [...nodes, button("read", "root", "Get reading")];
    const artifact = artifactOf(voice);
    nodes.push(
      {
        id: "pitch",
        parent: "root",
        kind: "canvas",
        slot: "pitch",
        values: voice.pitch ?? original(voice),
        fallback: original(voice),
        labels: Array.from(line),
        min: 3,
        max: 6.5,
      },
      stack("controls", "root", "row"),
      audio(artifact, "controls"),
    );
    if (voice.pitch) nodes.push(button("reset", "controls", "Reset intonation"));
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
    if (!voice) throw "Choose a voice";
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

const seconds = (ms: number | undefined) => (ms === undefined ? "" : String(ms / 1_000));

export const timeline: DevPlugin = {
  capabilities: [],
  surfaces: ["bottom-panel"],
  render: (_, { rows }) => [
    stack("root", null, "column"),
    ...rows
      .filter(({ kind }) => kind === "line")
      .slice(0, 50)
      .flatMap(({ id, text: line, time }) => [
        stack(`row:${id}`, "root", "row"),
        caption(`text:${id}`, `row:${id}`, line),
        field(`startMs:${id}`, `row:${id}`, "Start", seconds(time?.startMs), "s"),
        field(`endMs:${id}`, `row:${id}`, "End", seconds(time?.endMs), "s"),
      ]),
  ],
  act: () => ({}),
  setSlot(_, slot, value, { rows }) {
    const [end, id] = slot.split(":") as ["startMs" | "endMs", string];
    const { [end]: _old, ...time } =
      rows.find((row) => row.id === Number(id))?.time ?? ({} as Time);
    const ms = Math.round(Number(value) * 1_000);
    if (Number.isNaN(ms)) throw "Enter a time in seconds";
    const next: Time = value ? { ...time, [end]: ms } : time;
    if ((next.endMs ?? Infinity) < (next.startMs ?? 0)) throw "The end would come before the start";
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
        label: "Format",
        values: [format],
        options: ["SRT", "VTT"].map((label) => ({ value: label.toLowerCase(), label })),
        isMultiple: false,
      },
      {
        id: "skip",
        parent: "root",
        kind: "switch",
        slot: "skip",
        label: "Skip lines without a time",
        value: skip,
      },
      button("export", "root", "Export"),
      field(
        "paste",
        "root",
        "Import SRT / VTT",
        draft ?? "",
        "Paste the contents of a subtitle file",
        true,
      ),
      ...(draft ? [button("import", "root", "Add to the end of the script")] : []),
    ];
  },
  act({ ext }, action) {
    const { draft = "", ...options } = subtitleOf(ext);
    if (action === "export") throw NO_FILES;
    const cues = draft.split(/\n\n+/).map((cue) => cue.split("\n").slice(2).join(" "));
    return { ext: options, insert: cues.filter((line) => line !== "") };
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

export const audioExport: DevPlugin = {
  capabilities: ["read-voices"],
  surfaces: ["export-target"],
  render({ ext }) {
    const { gap = 0.3, skip = false } = (ext["viiiv.audio-export"] ?? {}) as AudioExport;
    return [
      stack("root", null, "column"),
      caption("gap-label", "root", `Gap between lines ${gap.toFixed(1)} s`),
      {
        id: "gap",
        parent: "root",
        kind: "slider",
        slot: "gap",
        value: gap,
        fallback: 0.3,
        min: 0,
        max: 5,
      },
      {
        id: "skip",
        parent: "root",
        kind: "switch",
        slot: "skip",
        label: "Skip lines without audio",
        value: skip,
      },
      button("export", "root", "Export WAV"),
    ];
  },
  act: () => {
    throw NO_FILES;
  },
  setSlot: ({ ext }, slot, value) => ({
    ext: { ...(ext["viiiv.audio-export"] as AudioExport), [slot]: value },
  }),
};

type AudioExport = { gap?: number; skip?: boolean };

const saved = new Map<string, Ext>();

export const templates: DevPlugin = {
  capabilities: ["manage-settings"],
  surfaces: ["settings-page", "plugin-page"],
  render(_, { surface }) {
    const isSettings = surface === "settings-page";
    const [action, label] = isSettings ? ["apply", "Use in this script"] : ["remove", "Remove"];
    return [
      stack("root", null, "column"),
      ...(saved.size === 0 ? [caption("empty", "root", "No templates yet")] : []),
      ...[...saved.keys()].flatMap((name) => [
        stack(`template:${name}`, "root", "row"),
        caption(`name:${name}`, `template:${name}`, name),
        button(`${action}:${name}`, `template:${name}`, label!),
      ]),
      ...(isSettings ? [field("save", "root", "Save as template", "", "Template name")] : []),
    ];
  },
  act(_, action) {
    const name = action.slice(action.indexOf(":") + 1);
    if (action.startsWith("apply:")) return { settings: { ...saved.get(name) } };
    saved.delete(name);
    return {};
  },
  setSlot(_, _slot, value, { settings }) {
    if (typeof value === "string" && value.trim() !== "") saved.set(value.trim(), settings);
    return {};
  },
};

const EVERYWHERE = Object.keys(SURFACES) as Surface[];

// Shows something at every surface, to see that each has its place.
export const everywhere: DevPlugin = {
  capabilities: [],
  surfaces: EVERYWHERE,
  render: ({ kind, ext }, { surface }) => [
    stack("root", null, surface.startsWith("line-") ? "row" : "column"),
    ...(kind === "section" && surface.startsWith("line-")
      ? []
      : [
          caption("text", "root", `Example: ${SURFACES[surface]}`),
          ...(surface === "line-row"
            ? []
            : [button("accept", "root", ext["com.example.everywhere"] ? "Applied" : "Apply")]),
        ]),
  ],
  act: () => ({ ext: true }),
  setSlot: () => ({}),
};

import {
  SURFACES,
  type Capability,
  type Row,
  type Shortcut,
  type Surface,
  type Time,
} from "@viiiv/client";
import type { SlotValue, UiNode } from "@viiiv/ui-tree";

import type { DevCheck } from "./devNotes";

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

// Without `own` it is the voice of the speaker.
type Voice = { style: string; own?: boolean; text?: string; pitch?: number[] };

type Ext = DevRow["ext"];

type Reply = {
  ext?: unknown;
  settings?: Ext;
  // Plugin Data, which no undo takes back.
  data?: unknown;
  insert?: string[];
  time?: { row: number; time: Time };
  // A file that this Host only pretends to write.
  file?: string;
  job?: () => { ext?: unknown };
  check?: DevCheck;
};

// `rows` and `settings` are those of the Script.
type Scene = {
  surface: Surface;
  rows: readonly DevRow[];
  settings: Ext;
  // The row where the person is.
  selected?: number | null;
};

export type DevPlugin = {
  capabilities: Capability[];
  surfaces: Surface[];
  shortcuts?: Shortcut[];
  render: (row: DevRow, scene: Scene) => UiNode[];
  act: (row: DevRow, action: string, scene: Scene) => Reply;
  setSlot: (row: DevRow, slot: string, value: SlotValue, scene: Scene) => Reply;
};

const shortcut = (
  title: string,
  keys: string | null,
  when: Shortcut["when"],
  surface: Surface,
  action: string,
  name = action,
): Shortcut => ({ name, title, description: null, keys, when, surface, action });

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

const audio = (artifact: string, parent: string): UiNode => ({
  id: "audio",
  parent,
  kind: "audio",
  label: "Play",
  artifact,
  action: "synthesize",
  isReady: artifacts.has(artifact),
});

const caption = (id: string, parent: string, shown: string): UiNode => ({
  id,
  parent,
  kind: "text",
  text: shown,
});

export const SPEAKER = "viiiv.plain-speaker";
type Speaker = { id: string; name: string; voices?: Record<string, string> };
export const castOf = (settings: Ext) => settings[SPEAKER] as Speaker[] | undefined;
const usualCast = SPEAKERS.map((name): Speaker => ({ id: name, name }));

export const speaker: DevPlugin = {
  capabilities: [],
  surfaces: ["speaker-picker", "line-form", "line-row", "inspector"],
  render({ kind, ext }, { surface, settings }) {
    const cast = castOf(settings) ?? usualCast;
    if (surface === "speaker-picker") {
      return [
        stack("root", null, "column"),
        ...cast.flatMap(({ id, name }) => [
          stack(`speaker:${id}`, "root", "row"),
          field(`name:${id}`, `speaker:${id}`, "Speaker name", name, "Name"),
          button(`remove:${id}`, `speaker:${id}`, "Remove"),
        ]),
        button("add", "root", "Add speaker"),
      ];
    }
    const root = stack("root", null, "row");
    if (kind === "section") return [root];
    const assigned = ext[SPEAKER] as string | undefined;
    if (surface === "line-row") {
      const name = cast.find(({ id }) => id === assigned)?.name ?? assigned;
      return name ? [root, caption("assigned", "root", name)] : [root];
    }
    return [
      root,
      {
        id: "speaker",
        parent: "root",
        kind: "toggle-group",
        slot: "speaker",
        label: "Speaker",
        values: cast.flatMap(({ id }) => (id === assigned ? [id] : [])),
        options: cast.map(({ id, name }) => ({ value: id, label: name })),
        isMultiple: false,
      },
    ];
  },
  act(_, action, { settings }) {
    const cast = castOf(settings) ?? usualCast;
    const name = `Speaker ${cast.length + 1}`;
    if (action === "add") return { ext: [...cast, { id: name, name }] };
    return { ext: cast.filter(({ id }) => action !== `remove:${id}`) };
  },
  setSlot(_, slot, value, { settings }) {
    if (slot === "speaker") return { ext: (value as string[] | null)?.[0] };
    const cast = castOf(settings) ?? usualCast;
    if (slot === "add") {
      return { ext: [...cast, ...(value as string[]).map((it) => JSON.parse(it) as Speaker)] };
    }
    if (typeof value !== "string" || value.trim() === "") throw "Enter a name";
    return { ext: cast.map((it) => (slot === `name:${it.id}` ? { ...it, name: value } : it)) };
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

function voiceOf(ext: Ext, settings: Ext): Voice | undefined {
  const voice = ext["viiiv.voicevox"] as Voice | undefined;
  if (voice?.own) return voice;
  const speaking = castOf(settings)?.find(({ id }) => id === ext[SPEAKER]);
  const style = speaking?.voices?.["viiiv.voicevox"];
  if (style === undefined) return undefined;
  // What was read in another voice does not count.
  return voice?.style === style ? voice : { style };
}

export const voicevox: DevPlugin = {
  surfaces: ["speaker-picker", "line-row", "inspector"],
  shortcuts: [
    shortcut("Get reading", "Mod+Shift+R", "line", "inspector", "read", "get-reading"),
    shortcut("Make voice", "Mod+Shift+P", "line", "inspector", "synthesize", "make-voice"),
    shortcut("Reset intonation", null, "line", "inspector", "reset", "reset-intonation"),
  ],
  capabilities: [
    { "read-ext": "speaker" },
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
  render({ kind, text: line, ext }, { surface, settings }) {
    const root = stack("root", null, "column");
    const list = hasSpeakers ? "Refresh voices" : "Load voices";
    if (surface === "speaker-picker") {
      const voices = hasSpeakers ? STYLES : [];
      return [
        root,
        ...voices.map(({ value, label }) => caption(`voice:${value}`, "root", label)),
        button("speakers", "root", list),
      ];
    }
    if (kind === "section") return [root];
    const voice = voiceOf(ext, settings);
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
  act(row, action, { settings }) {
    const voice = voiceOf(row.ext, settings);
    if (action === "speakers") {
      return {
        job() {
          hasSpeakers = true;
          return {};
        },
      };
    }
    if (!voice) throw "Choose a voice";
    if (action === "read") {
      return { job: () => ({ ext: { ...voice, pitch: undefined, text: row.text } }) };
    }
    if (action === "reset") return { ext: { ...voice, pitch: undefined } };
    return {
      job() {
        if (row.text.includes("!!")) throw "Can’t connect to VOICEVOX Engine";
        const read =
          voice.text === row.text ? voice : { ...voice, pitch: undefined, text: row.text };
        artifacts.set(artifactOf(read), synthesize(read.pitch ?? original(read)));
        return read === voice ? {} : { ext: read };
      },
    };
  },
  setSlot(row, slot, value, { settings }) {
    if (slot === "pitch") {
      const voice = voiceOf(row.ext, settings);
      return { ext: { ...voice, pitch: (value as number[] | null) ?? undefined } };
    }
    if (value === null) return { ext: undefined };
    const style = value as string;
    const own = { style, own: true };
    return { ext: own, job: () => ({ ext: { ...own, text: row.text } }) };
  },
};

const seconds = (ms: number | undefined) => (ms === undefined ? "" : String(ms / 1_000));

const CHECKS: Record<string, { category: string; title: string }> = {
  "check-typos": { category: "Typos", title: "Checking typos" },
  "check-readings": { category: "Readings", title: "Checking readings" },
};

export const cloudCheck: DevPlugin = {
  capabilities: [
    { "call-cloud": ["/v1/typo/check", "/v1/reading/check"] },
    { "read-ext": "voicevox" },
  ],
  surfaces: ["review-panel"],
  shortcuts: [
    shortcut("Check typos", "Mod+Shift+T", "script", "review-panel", "check-typos"),
    shortcut("Check readings", "Mod+Shift+Y", "script", "review-panel", "check-readings"),
    shortcut("Check typos in this line", null, "line", "review-panel", "check-typos-line"),
    shortcut("Check the reading of this line", null, "line", "review-panel", "check-readings-line"),
  ],
  render: (_, { selected = null }) => [
    stack("root", null, "row"),
    button("check-typos", "root", "Check typos"),
    button("check-readings", "root", "Check readings"),
    ...(selected === null
      ? []
      : [
          button("check-typos-line", "root", "Check typos in this line"),
          button("check-readings-line", "root", "Check the reading of this line"),
        ]),
  ],
  act(_, action, { rows, selected }) {
    const isLine = action.endsWith("-line");
    const { category, title } = CHECKS[action.replace(/-line$/, "")]!;
    const wanted = rows.filter(
      ({ id, kind, text }) => kind === "line" && text !== "" && (!isLine || id === selected),
    );
    if (wanted.length === 0) throw "There is nothing to check";
    return { check: { category, title, rows: wanted.map(({ id }) => id) } };
  },
  setSlot: () => ({}),
};

export const timeline: DevPlugin = {
  capabilities: [],
  surfaces: ["bottom-panel"],
  render: ({ ext }, { rows }) => [
    stack("root", null, "column"),
    stack("time", "root", "row"),
    caption("label", "time", "Position"),
    {
      id: "position",
      parent: "time",
      kind: "slider",
      slot: "position",
      value: (ext["viiiv.timeline"] as number | undefined) ?? 0,
      fallback: 0,
      min: 0,
      max: 60_000,
    },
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
    if (slot === "position") return { data: value };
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
  shortcuts: [shortcut("Export subtitles", "Mod+Shift+S", "script", "export-target", "export")],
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
  shortcuts: [shortcut("Export audio", "Mod+Shift+A", "script", "export-target", "export")],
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
  act: () => ({ file: "default.wav" }),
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
  // The app keeps both keys for itself.
  shortcuts: [
    shortcut("Apply", "Mod+Z", "row", "inspector", "accept"),
    shortcut("Apply to the script", "Mod+D", "script", "bottom-panel", "accept", "apply"),
  ],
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

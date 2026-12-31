import type { Capability } from "@viiiv/client";
import type { Text } from "@viiiv/i18n";

import {
  artifacts,
  audio,
  button,
  caption,
  stack,
  synthesize,
  voiceOfSpeaker,
  type DevPlugin,
  type DevRow,
} from "./devPlugins";
import { both } from "./devText";

type Command = Extract<Capability, { "run-command": unknown }>["run-command"];
type Ext = DevRow["ext"];
type Kept = { voice?: string; style?: string; speed?: number };
type Engine = {
  id: string;
  name: string;
  capabilities: Capability[];
  speeds?: { min: number; max: number; usual: number };
  voices: { value: string; label: string; base: number }[];
  styles: { value: string; label: Text; shift: number }[];
};

const RATIOS = { min: 0.5, max: 2, usual: 1 };

const speedOf = (value: number, fallback: number, { min, max }: typeof RATIOS) =>
  [
    stack("dial:speed", "root", "row"),
    caption("label:speed", "dial:speed", both(`Speed: ${value}`, `話速：${value}`)),
    {
      id: "speed",
      parent: "dial:speed",
      kind: "slider",
      slot: "speed",
      value,
      fallback,
      min,
      max,
    },
  ] as const;

// An engine that is only asked for its voices and for sounds.
function engine({ id, name, capabilities, speeds = RATIOS, voices, styles }: Engine): DevPlugin {
  let isLoaded = false;
  const kept = (ext: Ext) => (ext[id] ?? {}) as Kept;

  function spoken({ text, ext }: DevRow, settings: Ext) {
    const speaking = voiceOfSpeaker(ext, settings);
    if (speaking && speaking.plugin !== id) return undefined;
    const { voice = speaking?.value, style = styles[0]!.value, speed } = kept(ext);
    if (voice === undefined) return undefined;
    return { voice, style, speed: speed ?? kept(settings).speed ?? speeds.usual, text };
  }

  const artifactOf = (voice: NonNullable<ReturnType<typeof spoken>>) =>
    `${encodeURIComponent(JSON.stringify(voice))}.wav`;

  return {
    surfaces: ["speaker-picker", "settings-page", "line-form", "line-row", "inspector"],
    capabilities: [{ "read-ext": "speaker" }, ...capabilities],
    render(row, { surface, settings }) {
      const root = stack("root", null, "column");
      const usual = kept(settings).speed ?? speeds.usual;
      if (surface === "settings-page") return [root, ...speedOf(usual, speeds.usual, speeds)];
      const load = isLoaded
        ? both("Refresh voices", "声の一覧を更新")
        : both("Load voices", "声の一覧を読み込む");
      const listed = isLoaded ? voices : [];
      if (surface === "speaker-picker") {
        return [
          root,
          ...listed.map(({ value, label }) => caption(`voice:${value}`, "root", label)),
          button("speakers", "root", load),
        ];
      }
      if (row.kind === "section") return [root];
      const voice = spoken(row, settings);
      const sound = voice && row.text !== "" ? [audio(artifactOf(voice), "root")] : [];
      if (surface === "line-row") return [root, ...sound];
      const style = voice && {
        id: "style",
        parent: "root",
        kind: "select" as const,
        slot: "style",
        value: voice.style,
        options: styles.map(({ value, label }) => ({ value, label })),
      };
      if (surface === "line-form") return style && isLoaded ? [root, style] : [root];
      const speaking = voiceOfSpeaker(row.ext, settings);
      if (speaking && speaking.plugin !== id) return [root];
      return [
        root,
        {
          id: "voice",
          parent: "root",
          kind: "select",
          slot: "voice",
          value: voice?.voice ?? null,
          options: listed.map(({ value, label }) => ({ value, label })),
        },
        button("speakers", "root", load),
        ...(voice && style ? [style, ...speedOf(voice.speed, usual, speeds), ...sound] : []),
      ];
    },
    act(row, action, { settings }) {
      if (action === "speakers") {
        return {
          job() {
            isLoaded = true;
            return {};
          },
        };
      }
      const voice = spoken(row, settings);
      if (!voice) throw both("Choose a voice", "声を選んでください");
      return {
        job() {
          if (row.text.includes("!!")) {
            throw both(`No answer from ${name}`, `${name} から応答がありません`);
          }
          const base = voices.find(({ value }) => value === voice.voice)?.base ?? 5;
          const shift = styles.find(({ value }) => value === voice.style)?.shift ?? 0;
          const pitches = Array.from(row.text, () => base + shift);
          artifacts.set(artifactOf(voice), synthesize(pitches));
          return {};
        },
      };
    },
    setSlot: ({ ext }, slot, value) => ({ ext: { ...kept(ext), [slot]: value ?? undefined } }),
  };
}

export const coeiroink = engine({
  id: "viiiv.coeiroink",
  name: "COEIROINK",
  capabilities: [
    {
      "connect-http": {
        name: "engine",
        origin: "http://127.0.0.1:50032",
        routes: [
          { method: "GET", path: "/v1/speakers_path_variant" },
          { method: "GET", path: "/v1/speakers" },
          { method: "POST", path: "/v1/estimate_prosody" },
          { method: "POST", path: "/v1/synthesis" },
        ],
      },
    },
  ],
  voices: [{ value: "c:0", label: "Test COEIROINK", base: 5.1 }],
  styles: [
    { value: "calm", label: both("Calm", "おだやか"), shift: 0 },
    { value: "lively", label: both("Lively", "げんき"), shift: 0.3 },
  ],
});

const API = "/api/talk/v1";

export const voisona = engine({
  id: "viiiv.voisona",
  name: "VoiSona Talk",
  capabilities: [
    {
      "connect-http": {
        name: "app",
        origin: "http://127.0.0.1:32766",
        has_login: true,
        routes: [
          { method: "GET", path: `${API}/voices` },
          { method: "GET", path: `${API}/voices/{voice_name}/{voice_version}` },
          { method: "POST", path: `${API}/text-analyses` },
          { method: "GET", path: `${API}/text-analyses/{uuid}` },
          { method: "POST", path: `${API}/speech-syntheses` },
          { method: "GET", path: `${API}/speech-syntheses/{uuid}` },
          { method: "GET", path: `${API}/speech-syntheses/{uuid}/wav` },
          { method: "DELETE", path: `${API}/speech-syntheses/{uuid}` },
        ],
      },
    },
  ],
  voices: [{ value: "ja_JP:test", label: "Test VoiSona", base: 4.9 }],
  styles: [
    {
      value: "of-script",
      label: both("The style of the script", "台本の設定のスタイル"),
      shift: 0,
    },
    { value: "0", label: both("Happy", "うれしい"), shift: 0.4 },
  ],
});

const speaks = (name: string, args: Command["args"]): Capability => ({
  "run-command": {
    name,
    program: "voicepeak",
    places: [
      "/Applications/voicepeak.app/Contents/MacOS/voicepeak",
      "C:\\Program Files\\VOICEPEAK\\voicepeak.exe",
    ],
    args,
    folder: "artifacts",
    turns: { pause_ms: 1_000, limit_ms: 20_000, idle_ms: 2_000, attempts: 3 },
  },
});

export const voicepeak = engine({
  id: "viiiv.voicepeak",
  name: "VOICEPEAK",
  capabilities: [
    speaks("speakers", [{ literal: "--list-narrator" }]),
    speaks("emotions", [{ text: "--list-emotion=" }]),
    speaks("synthesize", [
      { text: "--say=" },
      { text: "--narrator=" },
      { text: "--emotion=" },
      { text: "--speed=" },
      { text: "--pitch=" },
      { literal: "--out" },
      "output",
    ]),
  ],
  speeds: { min: 50, max: 200, usual: 100 },
  voices: [{ value: "Test Narrator", label: "Test Narrator", base: 5.3 }],
  styles: [
    {
      value: "of-script",
      label: both("The emotion of the script", "台本の設定の感情"),
      shift: 0,
    },
    { value: "emotion:happy", label: both("happy", "幸せ"), shift: 0.4 },
  ],
});

const operates = (name: string, args: Command["args"]): Capability => ({
  "run-command": {
    name,
    program: "viiiv-aivoice2",
    places: ["/Applications/viiiv.app/Contents/MacOS/viiiv-aivoice2"],
    args,
    folder: "artifacts",
    turns: { pause_ms: 500, limit_ms: 140_000, idle_ms: 5_000, attempts: 1 },
  },
});

export const aivoice2 = engine({
  id: "viiiv.aivoice2",
  name: "A.I.VOICE2",
  capabilities: [
    operates("speakers", [{ literal: "list" }]),
    operates("synthesize", [
      { literal: "speak" },
      { text: "--text=" },
      { text: "--character=" },
      { text: "--volume=" },
      { text: "--speed=" },
      { text: "--pitch=" },
      { text: "--range=" },
      { text: "--styles=" },
      { text: "--position=" },
      { literal: "--out" },
      "output",
    ]),
  ],
  speeds: { min: 0.5, max: 4, usual: 1 },
  voices: [{ value: "Test Character", label: "Test Character", base: 5.5 }],
  styles: [
    {
      value: "of-script",
      label: both("The style of the script", "台本の設定のスタイル"),
      shift: 0,
    },
    { value: "style:慰め", label: "慰め", shift: 0.4 },
  ],
});

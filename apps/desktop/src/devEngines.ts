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

type Ext = DevRow["ext"];
type Kept = { voice?: string; style?: string; speed?: number };
type Engine = {
  id: string;
  name: string;
  connection: { name: string; origin: string; routes: { method: string; path: string }[] };
  hasLogin?: boolean;
  voices: { value: string; label: string; base: number }[];
  styles: { value: string; label: Text; shift: number }[];
};

const speedOf = (value: number, fallback: number) =>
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
      min: 0.5,
      max: 2,
    },
  ] as const;

// An engine that is only asked for its voices and for sounds.
function engine({ id, name, connection, hasLogin, voices, styles }: Engine): DevPlugin {
  let isLoaded = false;
  const kept = (ext: Ext) => (ext[id] ?? {}) as Kept;

  function spoken({ text, ext }: DevRow, settings: Ext) {
    const speaking = voiceOfSpeaker(ext, settings);
    if (speaking && speaking.plugin !== id) return undefined;
    const { voice = speaking?.value, style = styles[0]!.value, speed } = kept(ext);
    if (voice === undefined) return undefined;
    return { voice, style, speed: speed ?? kept(settings).speed ?? 1, text };
  }

  const artifactOf = (voice: NonNullable<ReturnType<typeof spoken>>) =>
    `${encodeURIComponent(JSON.stringify(voice))}.wav`;

  return {
    surfaces: ["speaker-picker", "settings-page", "line-form", "line-row", "inspector"],
    capabilities: [
      { "read-ext": "speaker" },
      { "connect-http": { ...connection, ...(hasLogin && { has_login: true }) } },
    ],
    render(row, { surface, settings }) {
      const root = stack("root", null, "column");
      const usual = kept(settings).speed ?? 1;
      if (surface === "settings-page") return [root, ...speedOf(usual, 1)];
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
        ...(voice && style ? [style, ...speedOf(voice.speed, usual), ...sound] : []),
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
  connection: {
    name: "engine",
    origin: "http://127.0.0.1:50032",
    routes: [
      { method: "GET", path: "/v1/speakers_path_variant" },
      { method: "GET", path: "/v1/speakers" },
      { method: "POST", path: "/v1/estimate_prosody" },
      { method: "POST", path: "/v1/synthesis" },
    ],
  },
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
  connection: {
    name: "app",
    origin: "http://127.0.0.1:32766",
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
  hasLogin: true,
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

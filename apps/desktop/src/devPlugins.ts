import { type Capability, type Row, type Shortcut, type Surface, type Time } from "@viiiv/client";
import { englishOf, wordsOf, type Text } from "@viiiv/i18n";
import type { SlotValue, UiNode as Node } from "@viiiv/ui-tree";

import { PROSODIC, READINGS, TYPOS, type DevCheck } from "./devNotes";
import { both } from "./devText";

type UiNode = Node<Text>;

const NO_FILES = both(
  "The development Host writes no files",
  "開発用のホストはファイルを書き出しません",
);
const SAMPLE_RATE = 8_000;
const MORA_SECONDS = 0.15;
const ENGINE = "http://127.0.0.1:50021";
const STYLES = [
  { value: "1", label: both("Test voice (low)", "テスト用の声（低）"), base: 4.6 },
  { value: "2", label: both("Test voice (high)", "テスト用の声（高）"), base: 5.4 },
];

// Each value belongs to one plugin, as ext does. The Script itself is the row 0.
export type DevRow = Row & { ext: Partial<Record<string, unknown>> };

// Without `own` it is the voice of the speaker.
type Voice = {
  style: string;
  own?: boolean;
  text?: string;
  pitch?: number[];
  // The style of the prosody that it speaks with.
  prosody?: string;
};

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
  title: Text,
  keys: string | null,
  when: Shortcut["when"],
  surface: Surface,
  action: string,
  name = action,
): Shortcut => ({ name, title, description: null, keys, when, surface, action });

export const artifacts = new Map<string, ArrayBuffer>();
let hasSpeakers = false;

export const stack = (id: string, parent: string | null, direction: "row" | "column"): UiNode => ({
  id,
  parent,
  kind: "stack",
  direction,
});
export const button = (action: string, parent: string, label: Text): UiNode => ({
  id: action,
  parent,
  kind: "button",
  label,
  action,
});

const field = (
  slot: string,
  parent: string,
  label: Text,
  value: Text,
  placeholder: Text,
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

export const audio = (artifact: string, parent: string): UiNode => ({
  id: "audio",
  parent,
  kind: "audio",
  label: both("Play", "再生"),
  artifact,
  action: "synthesize",
  isReady: artifacts.has(artifact),
});

export const caption = (id: string, parent: string, shown: Text): UiNode => ({
  id,
  parent,
  kind: "text",
  text: shown,
});

export const SPEAKER = "viiiv.plain-speaker";
type Speaker = { id: string; name: Text; voices?: Record<string, string> };
export const castOf = (settings: Ext) => settings[SPEAKER] as Speaker[] | undefined;
export const usualCast = [
  both("Narration", "ナレーション"),
  both("Speaker A", "話者 A"),
  both("Speaker B", "話者 B"),
  both("Speaker C", "話者 C"),
].map((name): Speaker => ({ id: englishOf(name), name }));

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
          field(
            `name:${id}`,
            `speaker:${id}`,
            both("Speaker name", "話者名"),
            name,
            both("Name", "名前"),
          ),
          button(`remove:${id}`, `speaker:${id}`, both("Remove", "削除")),
        ]),
        button("add", "root", both("Add speaker", "話者を追加")),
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
        label: both("Speaker", "話者"),
        values: cast.flatMap(({ id }) => (id === assigned ? [id] : [])),
        options: cast.map(({ id, name }) => ({ value: id, label: name })),
        isMultiple: false,
      },
    ];
  },
  act(_, action, { settings }) {
    const cast = castOf(settings) ?? usualCast;
    const number = cast.length + 1;
    const name = both(`Speaker ${number}`, `話者 ${number}`);
    if (action === "add") return { ext: [...cast, { id: englishOf(name), name }] };
    return { ext: cast.filter(({ id }) => action !== `remove:${id}`) };
  },
  setSlot(_, slot, value, { settings }) {
    if (slot === "speaker") return { ext: (value as string[] | null)?.[0] };
    const cast = castOf(settings) ?? usualCast;
    if (slot === "add") {
      return { ext: [...cast, ...(value as string[]).map((it) => JSON.parse(it) as Speaker)] };
    }
    if (typeof value !== "string" || value.trim() === "")
      throw both("Enter a name", "名前を入力してください");
    return { ext: cast.map((it) => (slot === `name:${it.id}` ? { ...it, name: value } : it)) };
  },
};

const PROSODY = "viiiv.cloud-prosody";
type Prosody = { text: string; style: string; words: string };
type Prosodic = {
  style?: string;
  isOff?: boolean;
  prosody?: Prosody;
  // The text that could not be read.
  unreadable?: string;
};
const prosodicOf = (ext: Ext) => (ext[PROSODY] ?? {}) as Prosodic;

// Nothing if it is turned off or about another text.
function prosodyOf({ text: line, ext }: DevRow, settings: Ext) {
  const { isOff, prosody } = prosodicOf(ext);
  return isOff || ignoresProsody(settings) || prosody?.text !== line ? undefined : prosody.style;
}

const ignoresProsody = (settings: Ext) => settings["viiiv.voicevox"] === "ignores-prosody";

const isRead = (voice: Voice, row: DevRow, settings: Ext) =>
  voice.text === row.text && voice.prosody === prosodyOf(row, settings);
const readAs = (voice: Voice, row: DevRow, settings: Ext): Voice => ({
  ...voice,
  pitch: undefined,
  text: row.text,
  prosody: prosodyOf(row, settings),
});

function original({ style, text = "", prosody }: Voice) {
  const base = STYLES.find(({ value }) => value === style)?.base ?? 5;
  const range = prosody === undefined ? 10 : 6;
  return Array.from(text).map((mora) => base + ((mora.codePointAt(0) ?? 0) % 7) / range);
}

const artifactOf = (voice: Voice) => `${encodeURIComponent(JSON.stringify(voice))}.wav`;

export function synthesize(pitches: readonly number[]) {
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

// The voice that the speaker of a line has, from the only plugin that speaks for them.
export function voiceOfSpeaker(ext: Ext, settings: Ext) {
  const speaking = castOf(settings)?.find(({ id }) => id === ext[SPEAKER]);
  const voices = speaking?.voices ?? {};
  const plugin = Object.keys(voices).reduce<string | undefined>(
    (first, id) => (first !== undefined && first < id ? first : id),
    undefined,
  );
  return plugin === undefined ? undefined : { plugin, value: voices[plugin]! };
}

function voiceOf(ext: Ext, settings: Ext): Voice | undefined {
  const voice = ext["viiiv.voicevox"] as Voice | undefined;
  const speaking = voiceOfSpeaker(ext, settings);
  if (speaking && speaking.plugin !== "viiiv.voicevox") return undefined;
  if (voice?.own) return voice;
  const style = speaking?.value;
  if (style === undefined) return undefined;
  // What was read in another voice does not count.
  return voice?.style === style ? voice : { style };
}

export const voicevox: DevPlugin = {
  surfaces: ["speaker-picker", "settings-page", "line-row", "inspector"],
  shortcuts: [
    shortcut(
      both("Get reading", "読みを取得"),
      "Mod+Shift+R",
      "line",
      "inspector",
      "read",
      "get-reading",
    ),
    shortcut(
      both("Make voice", "音声を作る"),
      "Mod+Shift+P",
      "line",
      "inspector",
      "synthesize",
      "make-voice",
    ),
    shortcut(
      both("Reset intonation", "抑揚を元に戻す"),
      null,
      "line",
      "inspector",
      "reset",
      "reset-intonation",
    ),
  ],
  capabilities: [
    { "read-ext": "speaker" },
    { "read-ext": "cloud-prosody" },
    {
      "connect-http": {
        name: "engine",
        origin: ENGINE,
        routes: [
          { method: "GET", path: "/speakers" },
          { method: "POST", path: "/audio_query" },
          { method: "POST", path: "/mora_data" },
          { method: "POST", path: "/synthesis" },
        ],
      },
    },
  ],
  render(row, { surface, settings }) {
    const { kind, text: line, ext } = row;
    const root = stack("root", null, "column");
    if (surface === "settings-page") {
      const label = both("Use the prosody from the viiiv Cloud", "viiiv Cloud の韻律を使う");
      const value = !ignoresProsody(settings);
      return [
        root,
        { id: "use-prosody", parent: "root", kind: "switch", slot: "use-prosody", label, value },
      ];
    }
    const list = hasSpeakers
      ? both("Refresh voices", "声の一覧を更新")
      : both("Load voices", "声の一覧を読み込む");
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
      return [root, audio(isRead(voice, row, settings) ? artifactOf(voice) : "unread", "root")];
    }
    const speaking = voiceOfSpeaker(ext, settings);
    if (speaking && speaking.plugin !== "viiiv.voicevox") return [root];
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
    if (prosodyOf(row, {}) !== undefined) {
      const note = ignoresProsody(settings)
        ? both(
            "The prosody from the viiiv Cloud is turned off in the script settings",
            "viiiv Cloud の韻律は、台本の設定でオフになっています",
          )
        : isRead(voice, row, settings)
          ? both(
              "Speaks with the prosody from the viiiv Cloud. The script settings can turn it off",
              "viiiv Cloud の韻律で話します。台本の設定でオフにできます",
            )
          : both(
              "The prosody from the viiiv Cloud is not in the voice yet",
              "viiiv Cloud の韻律は、まだ音声に反映されていません",
            );
      nodes.push(caption("prosody", "root", note));
    }
    if (!isRead(voice, row, settings))
      return [...nodes, button("read", "root", both("Get reading", "読みを取得"))];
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
    if (voice.pitch)
      nodes.push(button("reset", "controls", both("Reset intonation", "抑揚を元に戻す")));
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
    if (!voice) throw both("Choose a voice", "声を選んでください");
    if (action === "read") {
      return { job: () => ({ ext: readAs(voice, row, settings) }) };
    }
    if (action === "reset") return { ext: { ...voice, pitch: undefined } };
    return {
      job() {
        if (row.text.includes("!!"))
          throw both("Can’t connect to VOICEVOX Engine", "VOICEVOX Engine に接続できません");
        const read = isRead(voice, row, settings) ? voice : readAs(voice, row, settings);
        artifacts.set(artifactOf(read), synthesize(read.pitch ?? original(read)));
        return read === voice ? {} : { ext: read };
      },
    };
  },
  setSlot(row, slot, value, { settings }) {
    if (slot === "use-prosody") return { ext: value === false ? "ignores-prosody" : undefined };
    if (slot === "pitch") {
      const voice = voiceOf(row.ext, settings);
      return { ext: { ...voice, pitch: (value as number[] | null) ?? undefined } };
    }
    if (value === null) return { ext: undefined };
    const style = value as string;
    const own = { style, own: true };
    return { ext: own, job: () => ({ ext: readAs(own, row, settings) }) };
  },
};

const seconds = (ms: number | undefined) => (ms === undefined ? "" : String(ms / 1_000));

const CHECKS: Record<string, { category: Text; title: Text }> = {
  "check-typos": { category: TYPOS, title: both("Checking typos", "誤字のチェック") },
  "check-readings": { category: READINGS, title: both("Checking readings", "読みのチェック") },
};

export const cloudCheck: DevPlugin = {
  capabilities: [
    { "call-cloud": ["/v1/typo/check", "/v1/reading/check"] },
    { "read-ext": "voicevox" },
  ],
  surfaces: ["review-panel"],
  shortcuts: [
    shortcut(
      both("Check typos", "誤字をチェック"),
      "Mod+Shift+T",
      "script",
      "review-panel",
      "check-typos",
    ),
    shortcut(
      both("Check readings", "読みをチェック"),
      "Mod+Shift+Y",
      "script",
      "review-panel",
      "check-readings",
    ),
    shortcut(
      both("Check typos in this line", "この行の誤字をチェック"),
      null,
      "line",
      "review-panel",
      "check-typos-line",
    ),
    shortcut(
      both("Check the reading of this line", "この行の読みをチェック"),
      null,
      "line",
      "review-panel",
      "check-readings-line",
    ),
  ],
  render: (_, { selected = null }) => [
    stack("root", null, "row"),
    button("check-typos", "root", both("Check typos", "誤字をチェック")),
    button("check-readings", "root", both("Check readings", "読みをチェック")),
    ...(selected === null
      ? []
      : [
          button(
            "check-typos-line",
            "root",
            both("Check typos in this line", "この行の誤字をチェック"),
          ),
          button(
            "check-readings-line",
            "root",
            both("Check the reading of this line", "この行の読みをチェック"),
          ),
        ]),
  ],
  act(_, action, { rows, selected }) {
    const isLine = action.endsWith("-line");
    const { category, title } = CHECKS[action.replace(/-line$/, "")]!;
    const wanted = rows.filter(
      ({ id, kind, text }) => kind === "line" && text !== "" && (!isLine || id === selected),
    );
    if (wanted.length === 0)
      throw both("There is nothing to check", "チェックするものがありません");
    return { check: { category, title, rows: wanted.map(({ id }) => id) } };
  },
  setSlot: () => ({}),
};

const PROSODY_STYLES = [
  both("Plain", "標準"),
  both("Happy", "喜び"),
  both("Angry", "怒り"),
  both("Sad", "悲しみ"),
  both("Surprised", "驚き"),
  both("Whispering", "ささやき"),
  both("Sleepy", "眠たげ"),
].map((label) => ({ value: englishOf(label).toLowerCase(), label }));

type Word = { surface: string; reading: string; accent: string };
type Setup = { style?: string; words?: Record<string, Word> };
const setupOf = (settings: Ext) => (settings[PROSODY] ?? {}) as Setup;

function chooseStyle(style: string | undefined): UiNode[] {
  const isOwn = style !== undefined && !PROSODY_STYLES.some(({ value }) => value === style);
  const own = isOwn ? [{ value: "own", label: both("Own words", "自由記述") }] : [];
  return [
    stack("styles", "root", "row"),
    caption("style-label", "styles", both("Style", "スタイル")),
    {
      id: "style",
      parent: "styles",
      kind: "select",
      slot: "style",
      value: isOwn ? "own" : (style ?? null),
      options: [...PROSODY_STYLES, ...own],
    },
    field(
      "own-style",
      "root",
      both("Style in own words", "スタイルを文章で指定"),
      isOwn ? style : "",
      both("Calm and slow, in Japanese", "落ち着いて、ゆっくりと"),
    ),
  ];
}

function extract(row: DevRow, settings: Ext): Prosodic {
  const { words = {}, style = "plain" } = setupOf(settings);
  const used = Object.values(words).filter(
    ({ surface, reading }) => surface && reading && row.text.includes(surface),
  );
  const line = prosodicOf(row.ext);
  const prosody = {
    text: row.text,
    style: line.style ?? style,
    words: JSON.stringify(used),
  };
  return { ...line, isOff: undefined, prosody, unreadable: undefined };
}

const CANNOT_READ = both(
  "The viiiv Cloud can’t read this line. Change the text or add its words to the dictionary",
  "viiiv Cloud はこの行を読めません。台詞を変えるか、単語を辞書に追加してください",
);
const IS_OFF = both("The prosody is turned off", "韻律はオフになっています");
const IS_FRESH = both("The prosody is up to date", "韻律は最新です");
const TEXT_CHANGED = both(
  "The text has changed, so the prosody is not used. Extract it again",
  "台詞が変わったため、韻律は使われません。もう一度抽出してください",
);
const isUnreadable = (row: DevRow) => row.text.includes("???");

function stateOf(row: DevRow, settings: Ext) {
  const { prosody, isOff, unreadable } = prosodicOf(row.ext);
  if (!isOff && unreadable === row.text) return CANNOT_READ;
  if (!prosody) return both("No prosody yet", "韻律はまだありません");
  if (isOff) return IS_OFF;
  if (prosody.text !== row.text) return TEXT_CHANGED;
  const { style, words } = extract(row, settings).prosody!;
  return prosody.style === style && prosody.words === words
    ? IS_FRESH
    : both(
        "The style or the dictionary has changed. Extract the prosody again to hear it",
        "スタイルか辞書が変わりました。反映するには韻律をもう一度抽出してください",
      );
}

const heard = (row: DevRow, settings: Ext): Prosodic =>
  isUnreadable(row) ? { ...prosodicOf(row.ext), unreadable: row.text } : extract(row, settings);

export const cloudProsody: DevPlugin = {
  capabilities: [{ "call-cloud": ["/v1/prosody/extract"] }],
  surfaces: ["inspector", "review-panel", "settings-page"],
  shortcuts: [
    shortcut(
      both("Extract prosody", "韻律を抽出"),
      null,
      "script",
      "review-panel",
      "extract-all",
      "extract",
    ),
    shortcut(
      both("Extract prosody of this line", "この行の韻律を抽出"),
      null,
      "line",
      "inspector",
      "extract",
      "extract-line",
    ),
  ],
  render(row, { surface, settings }) {
    const root = stack("root", null, "column");
    if (surface === "review-panel")
      return [root, button("extract-all", "root", both("Extract prosody", "韻律を抽出"))];
    if (surface === "settings-page") {
      const { style, words = {} } = setupOf(settings);
      const note = both(
        "Dictionary. The accent is the mora after which the pitch falls, or 0 if it stays",
        "辞書。アクセントには、直後で音が下がるモーラの番号を入れます。下がらない語は 0 です",
      );
      return [
        root,
        ...chooseStyle(style),
        caption("dictionary", "root", note),
        ...Object.entries(words).flatMap(([id, { surface: word, reading, accent }]) => [
          stack(`word:${id}`, "root", "row"),
          field(
            `surface:${id}`,
            `word:${id}`,
            both("Word", "単語"),
            word,
            both("As in the text", "台詞での表記"),
          ),
          field(
            `reading:${id}`,
            `word:${id}`,
            both("Reading", "読み"),
            reading,
            both("In kana", "かな"),
          ),
          field(
            `accent:${id}`,
            `word:${id}`,
            both("Accent", "アクセント"),
            accent,
            both("Automatic", "自動"),
          ),
          button(`remove-word:${id}`, `word:${id}`, both("Remove", "削除")),
        ]),
        button("add-word", "root", both("Add word", "単語を追加")),
      ];
    }
    if (row.kind === "section") return [root];
    const { style, prosody, isOff = false } = prosodicOf(row.ext);
    const nodes = [root, ...chooseStyle(style), caption("state", "root", stateOf(row, settings))];
    if (prosody) {
      nodes.push({
        id: "use",
        parent: "root",
        kind: "switch",
        slot: "use",
        label: both("Use for the voice", "音声に使う"),
        value: !isOff,
      });
    }
    if (row.text === "" && !prosody) return nodes;
    nodes.push(stack("controls", "root", "row"));
    if (row.text !== "") {
      nodes.push(
        button(
          "extract",
          "controls",
          prosody ? both("Extract again", "もう一度抽出") : both("Extract prosody", "韻律を抽出"),
        ),
      );
    }
    if (prosody) nodes.push(button("clear", "controls", both("Clear prosody", "韻律を消去")));
    return nodes;
  },
  act(row, action, { rows, settings }) {
    if (action === "clear") {
      const { style } = prosodicOf(row.ext);
      return { ext: style === undefined ? undefined : { style } };
    }
    if (action === "extract") {
      return {
        job: () => ({ ext: heard(row, settings) }),
      };
    }
    if (action === "extract-all") {
      const lines = rows.filter(({ kind, text }) => kind === "line" && text !== "");
      const reasonOf = (line: DevRow) => {
        const state = stateOf(line, settings);
        if (state === CANNOT_READ)
          return both("the viiiv Cloud can’t read these lines", "viiiv Cloud が読めない行です");
        if (state === IS_FRESH) return both("prosody is up to date", "韻律が最新です");
        return state === IS_OFF ? both("prosody is turned off", "韻律がオフです") : null;
      };
      const wanted = lines.filter((line) => reasonOf(line) === null);
      const counts = new Map<Text, number>();
      for (const line of lines) {
        const reason = reasonOf(line);
        if (reason !== null) counts.set(reason, (counts.get(reason) ?? 0) + 1);
      }
      return {
        check: {
          category: PROSODIC,
          title: both("Extracting prosody", "韻律の抽出"),
          rows: wanted.map(({ id }) => id),
          maxRows: 32,
          skipped: [...counts].map(([reason, count]) => ({ reason, count })),
          extOf: (line) => heard(line, settings),
        },
      };
    }
    const { words = {}, ...setup } = setupOf(settings);
    if (action === "add-word") {
      const id = Math.max(0, ...Object.keys(words).map(Number)) + 1;
      return {
        ext: { ...setup, words: { ...words, [id]: { surface: "", reading: "", accent: "" } } },
      };
    }
    const { [action.replace("remove-word:", "")]: _, ...rest } = words;
    return { ext: { ...setup, words: rest } };
  },
  setSlot(row, slot, value, { settings, surface }) {
    const isSetup = surface === "settings-page";
    const old = isSetup ? setupOf(settings) : prosodicOf(row.ext);
    if (slot === "use") return { ext: { ...old, isOff: value === false } };
    if (slot === "style") return { ext: { ...old, style: (value as string | null) ?? undefined } };
    if (slot === "own-style") return { ext: { ...old, style: (value as string) || undefined } };
    const [part, id] = slot.split(":") as [keyof Word, string];
    const { words = {}, ...setup } = setupOf(settings);
    return { ext: { ...setup, words: { ...words, [id]: { ...words[id]!, [part]: value } } } };
  },
};

export const timeline: DevPlugin = {
  capabilities: [],
  surfaces: ["bottom-panel"],
  render: ({ ext }, { rows }) => [
    stack("root", null, "column"),
    stack("time", "root", "row"),
    caption("label", "time", both("Position", "再生位置")),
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
        field(
          `startMs:${id}`,
          `row:${id}`,
          both("Start", "開始"),
          seconds(time?.startMs),
          both("s", "秒"),
        ),
        field(
          `endMs:${id}`,
          `row:${id}`,
          both("End", "終了"),
          seconds(time?.endMs),
          both("s", "秒"),
        ),
      ]),
  ],
  act: () => ({}),
  setSlot(_, slot, value, { rows }) {
    if (slot === "position") return { data: value };
    const [end, id] = slot.split(":") as ["startMs" | "endMs", string];
    const { [end]: _old, ...time } =
      rows.find((row) => row.id === Number(id))?.time ?? ({} as Time);
    const ms = Math.round(Number(value) * 1_000);
    if (Number.isNaN(ms)) throw both("Enter a time in seconds", "時刻を秒で入力してください");
    const next: Time = value ? { ...time, [end]: ms } : time;
    if ((next.endMs ?? Infinity) < (next.startMs ?? 0))
      throw both("The end would come before the start", "終了が開始より前になります");
    return { time: { row: Number(id), time: next } };
  },
};

type Subtitle = { format: string; skip: boolean; draft?: string };

export const subtitle: DevPlugin = {
  capabilities: [],
  surfaces: ["export-target"],
  shortcuts: [
    shortcut(
      both("Export subtitles", "字幕を書き出す"),
      "Mod+Shift+S",
      "script",
      "export-target",
      "export",
    ),
  ],
  render({ ext }) {
    const { format, skip, draft } = subtitleOf(ext);
    return [
      stack("root", null, "column"),
      {
        id: "format",
        parent: "root",
        kind: "toggle-group",
        slot: "format",
        label: both("Format", "形式"),
        values: [format],
        options: ["SRT", "VTT"].map((label) => ({ value: label.toLowerCase(), label })),
        isMultiple: false,
      },
      {
        id: "skip",
        parent: "root",
        kind: "switch",
        slot: "skip",
        label: both("Skip lines without a time", "時刻のない行を飛ばす"),
        value: skip,
      },
      button("export", "root", both("Export", "書き出す")),
      field(
        "paste",
        "root",
        both("Import SRT / VTT", "SRT / VTT を読み込む"),
        draft ?? "",
        both("Paste the contents of a subtitle file", "字幕ファイルの内容を貼り付けてください"),
        true,
      ),
      ...(draft
        ? [button("import", "root", both("Add to the end of the script", "台本の末尾に追加"))]
        : []),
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
  shortcuts: [
    shortcut(
      both("Export audio", "音声を書き出す"),
      "Mod+Shift+A",
      "script",
      "export-target",
      "export",
    ),
  ],
  render({ ext }) {
    const {
      gap = 0.3,
      rate = "same",
      skip = false,
    } = (ext["viiiv.audio-export"] ?? {}) as AudioExport;
    return [
      stack("root", null, "column"),
      caption(
        "gap-label",
        "root",
        both(`Gap between lines ${gap.toFixed(1)} s`, `行の間 ${gap.toFixed(1)} 秒`),
      ),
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
      caption("rate-label", "root", both("Sampling rate", "サンプリングレート")),
      {
        id: "rate",
        parent: "root",
        kind: "select",
        slot: "rate",
        value: rate,
        options: [
          { value: "same", label: both("Same as the first audio", "最初の音声と同じ") },
          { value: "24000", label: "24,000 Hz" },
          { value: "44100", label: "44,100 Hz" },
          { value: "48000", label: "48,000 Hz" },
        ],
      },
      {
        id: "skip",
        parent: "root",
        kind: "switch",
        slot: "skip",
        label: both("Skip lines without audio", "音声のない行を飛ばす"),
        value: skip,
      },
      button("export", "root", both("Export WAV", "WAV を書き出す")),
    ];
  },
  act: () => ({ file: "default.wav" }),
  setSlot: ({ ext }, slot, value) => ({
    ext: { ...(ext["viiiv.audio-export"] as AudioExport), [slot]: value },
  }),
};

type AudioExport = { gap?: number; rate?: string; skip?: boolean };

const saved = new Map<string, Ext>();

export const templates: DevPlugin = {
  capabilities: ["manage-settings"],
  surfaces: ["settings-page", "plugin-page"],
  render(_, { surface }) {
    const isSettings = surface === "settings-page";
    const [action, label] = isSettings
      ? ["apply", both("Use in this script", "この台本に適用")]
      : ["remove", both("Remove", "削除")];
    return [
      stack("root", null, "column"),
      ...(saved.size === 0
        ? [caption("empty", "root", both("No templates yet", "テンプレートはまだありません"))]
        : []),
      ...[...saved.keys()].flatMap((name) => [
        stack(`template:${name}`, "root", "row"),
        caption(`name:${name}`, `template:${name}`, name),
        button(`${action}:${name}`, `template:${name}`, label!),
      ]),
      ...(isSettings
        ? [
            field(
              "save",
              "root",
              both("Save as template", "テンプレートとして保存"),
              "",
              both("Template name", "テンプレート名"),
            ),
          ]
        : []),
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

const EVERYWHERE = Object.keys(wordsOf("en").surfaces) as Surface[];

// Shows something at every surface, to see that each has its place.
export const everywhere: DevPlugin = {
  capabilities: [],
  surfaces: EVERYWHERE,
  // The app keeps both keys for itself.
  shortcuts: [
    shortcut(both("Apply", "適用"), "Mod+Z", "row", "inspector", "accept"),
    shortcut(
      both("Apply to the script", "台本に適用"),
      "Mod+D",
      "script",
      "bottom-panel",
      "accept",
      "apply",
    ),
  ],
  render: ({ kind, ext }, { surface }) => [
    stack("root", null, surface.startsWith("line-") ? "row" : "column"),
    ...(kind === "section" && surface.startsWith("line-")
      ? []
      : [
          caption(
            "text",
            "root",
            both(
              `Example: ${wordsOf("en").surfaces[surface]}`,
              `例：${wordsOf("ja").surfaces[surface]}`,
            ),
          ),
          ...(surface === "line-row"
            ? []
            : [
                button(
                  "accept",
                  "root",
                  ext["com.example.everywhere"]
                    ? both("Applied", "適用済み")
                    : both("Apply", "適用"),
                ),
              ]),
        ]),
  ],
  act: () => ({ ext: true }),
  setSlot: () => ({}),
};

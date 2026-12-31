import type {
  AppStatus,
  Capability,
  Category,
  Login,
  Offer,
  Plugin,
  Store,
  Surface,
} from "@viiiv/client";
import { type Text } from "@viiiv/i18n";

import {
  audioExport,
  cloudCheck,
  cloudProsody,
  everywhere,
  SPEAKER,
  speaker,
  subtitle,
  templates,
  timeline,
  voicevox,
  type DevPlugin,
} from "./devPlugins";
import { aivoice2, coeiroink, voicepeak, voisona } from "./devEngines";
import { both } from "./devText";

const ASK_MS = 300;
const RELEASE = { version: "0.1.0", notes: "A test release." };

type Release = Omit<Offer, "sha256" | "surfaces"> & { behavior: DevPlugin };
type Held = {
  release: Release;
  isSideloaded: boolean;
  isEnabled: boolean;
  approved: string[];
  // Only if a person has changed it.
  origin: string | null;
  program: string | null;
  user: string | null;
};

const marker = (capabilities: Capability[]): DevPlugin => ({
  capabilities,
  surfaces: ["inspector"],
  render: () => [
    { id: "root", parent: null, kind: "stack", direction: "row" },
    {
      id: "text",
      parent: "root",
      kind: "text",
      text: both("A test Plugin", "テスト用のプラグイン"),
    },
  ],
  act: () => ({}),
  setSlot: () => ({}),
});

const reads = (namespace: string): Capability => ({ "read-ext": namespace });
const encodes: Capability = {
  "run-command": {
    name: "encode",
    program: "ffmpeg",
    args: [{ literal: "-i" }, "path", { choice: ["wav", "mp3"] }],
    folder: "artifacts",
  },
};

const DESCRIPTIONS: Record<string, Text> = {
  "viiiv.plain-speaker": both("Name who speaks each line", "それぞれの行を誰が話すかを決めます"),
  "viiiv.timeline": both(
    "Set when each line starts and ends",
    "それぞれの行の開始と終了の時刻を決めます",
  ),
  "viiiv.templates": both(
    "Reuse script settings in other scripts",
    "台本の設定をほかの台本でも使えるようにします",
  ),
  "viiiv.audio-export": both(
    "Join the audio of all lines into one WAV",
    "すべての行の音声を 1 つの WAV にまとめます",
  ),
  "viiiv.subtitle": both("Export and import SRT / VTT", "SRT / VTT を書き出し、読み込みます"),
  "viiiv.voicevox": both(
    "Readings, intonation and voices from VOICEVOX Engine",
    "VOICEVOX Engine で読みと抑揚を付け、音声を作ります",
  ),
  "viiiv.coeiroink": both(
    "Voices, accents and styles from COEIROINK on this PC",
    "この PC の COEIROINK で、アクセントとスタイルを決めて音声を作ります",
  ),
  "viiiv.voisona": both(
    "Voices, accents and emotions from VoiSona Talk on this PC",
    "この PC の VoiSona Talk で、アクセントと感情を決めて音声を作ります",
  ),
  "viiiv.voicepeak": both(
    "Voices and emotions from VOICEPEAK on this PC",
    "この PC の VOICEPEAK で、感情を決めて音声を作ります",
  ),
  "viiiv.aivoice2": both(
    "Voices and styles from A.I.VOICE2 on this PC (Mac only)",
    "この PC の A.I.VOICE2 で、スタイルを決めて音声を作ります（Mac のみ）",
  ),
  "viiiv.cloud-check": both(
    "Find typos and misreadings with the viiiv Cloud",
    "viiiv Cloud で誤字と読み間違いを見つけます",
  ),
  "viiiv.cloud-prosody": both(
    "Expressive intonation and timing from the viiiv Cloud, for voices from VOICEVOX",
    "viiiv Cloud で VOICEVOX の声に表情豊かな抑揚と間を付けます",
  ),
};

function release(
  id: string,
  tier: Offer["tier"],
  version: string,
  name: Text,
  behavior: DevPlugin,
  category: Category = "other",
): Release {
  return {
    id,
    tier,
    version,
    name,
    description: DESCRIPTIONS[id] ?? both("A test Plugin", "テスト用のプラグイン"),
    category,
    behavior,
  };
}

const VERIFIED = "com.example.verified";
const builtIn = [
  release(
    "viiiv.plain-speaker",
    "built-in",
    "0.1.0",
    both("Plain Speaker", "話者の割り当て"),
    speaker,
    "speakers",
  ),
  release(
    "viiiv.timeline",
    "built-in",
    "0.1.0",
    both("Timeline", "タイムライン"),
    timeline,
    "visuals",
  ),
  release("viiiv.templates", "built-in", "0.1.0", both("Templates", "テンプレート"), templates),
  release(
    "viiiv.audio-export",
    "built-in",
    "0.1.0",
    both("Audio Export", "音声の書き出し"),
    audioExport,
    "export",
  ),
  release("viiiv.subtitle", "built-in", "0.1.0", both("Subtitles", "字幕"), subtitle, "export"),
];
const engines = [
  release("viiiv.voicevox", "official", "0.1.0", "VOICEVOX", voicevox, "speakers"),
  release("viiiv.coeiroink", "official", "0.1.0", "COEIROINK", coeiroink, "speakers"),
  release("viiiv.voisona", "official", "0.1.0", "VoiSona", voisona, "speakers"),
  release("viiiv.voicepeak", "official", "0.1.0", "VOICEPEAK", voicepeak, "speakers"),
  release("viiiv.aivoice2", "official", "0.1.0", "A.I.VOICE2", aivoice2, "speakers"),
];
const cloud = release(
  "viiiv.cloud-check",
  "official",
  "0.1.0",
  both("Typo & Reading Check", "誤字と読みのチェック"),
  cloudCheck,
  "writing",
);
const prosody = release(
  "viiiv.cloud-prosody",
  "official",
  "0.1.0",
  both("Cloud Prosody", "クラウド韻律"),
  cloudProsody,
  "speakers",
);
// Each newer release appears once the older one is installed. The last asks for nothing new.
const verified = [
  release(
    VERIFIED,
    "verified",
    "0.1.0",
    both("Verified example", "確認済みの例"),
    marker([reads("pitch")]),
  ),
  release(
    VERIFIED,
    "verified",
    "0.2.0",
    both("Verified example", "確認済みの例"),
    marker([reads("pitch"), reads("speed")]),
  ),
  release(
    VERIFIED,
    "verified",
    "0.3.0",
    both("Verified example", "確認済みの例"),
    marker([reads("pitch"), reads("speed")]),
  ),
];
const everywhereElse = release(
  "com.example.everywhere",
  "verified",
  "0.1.0",
  both("Everywhere example", "全表示場所の例"),
  everywhere,
);
const thirdParty = release(
  "com.example.third",
  "third-party",
  "0.1.0",
  both("Third-party example", "サードパーティーの例"),
  marker([]),
);

const hold = (made: Release, isSideloaded = false): Held => ({
  release: made,
  isSideloaded,
  isEnabled: true,
  approved: [],
  origin: null,
  program: null,
  user: null,
});

const held = new Map(builtIn.map((made) => [made.id, hold(made)]));
let catalog: Store["catalog"] = { state: "unread" };
let app: AppStatus = { version: "0.0.0", state: "unchecked" };
let storeChanged = () => {};

const hashOf = ({ id, version }: Release) => `${id}@${version}`;
const offerOf = ({ behavior, ...offer }: Release): Offer => ({
  ...offer,
  surfaces: behavior.surfaces,
  sha256: hashOf({ behavior, ...offer }),
});

function get(id: string) {
  const plugin = held.get(id);
  if (!plugin) throw both(`${id} is not installed`, `${id} はインストールされていません`);
  return plugin;
}

export const find = (id: string) => get(id).release;
export const enabled = (surface: Surface) =>
  [...held].flatMap(([id, { isEnabled, release: made }]) =>
    isEnabled && made.behavior.surfaces.includes(surface) ? [id] : [],
  );

const isPending =
  ({ approved }: Held) =>
  (capability: Capability) =>
    !approved.includes(JSON.stringify(capability));

export function isApproved(id: string) {
  const plugin = get(id);
  return !plugin.release.behavior.capabilities.some(isPending(plugin));
}

function offered(): Release[] {
  const installed = held.get(VERIFIED)?.release.version ?? "";
  const next = verified.find(({ version }) => version > installed);
  return [
    ...engines,
    cloud,
    prosody,
    ...(catalog.state === "read" ? [...(next ? [next] : []), everywhereElse, thirdParty] : []),
  ];
}

function view(plugin: Held): Plugin {
  const { release: made, isSideloaded, isEnabled, origin, program, user } = plugin;
  const { capabilities } = made.behavior;
  const update = offered().find(({ id, version }) => id === made.id && version > made.version);
  return {
    id: made.id,
    name: made.name,
    description: made.description,
    category: made.category,
    surfaces: made.behavior.surfaces,
    keepsSpeakers: made.id === SPEAKER,
    shortcuts: made.behavior.shortcuts ?? [],
    version: made.version,
    tier: made.tier,
    isSideloaded,
    isEnabled,
    approved: capabilities.filter((capability) => !isPending(plugin)(capability)),
    pending: capabilities.filter(isPending(plugin)),
    endpoints: capabilities.flatMap((capability) => {
      if (typeof capability !== "object" || !("connect-http" in capability)) return [];
      const { name, origin: declared, has_login } = capability["connect-http"];
      return [{ name, declared, origin: origin ?? declared, login: has_login ? { user } : null }];
    }),
    programs: [
      ...new Map(
        capabilities.flatMap((capability) => {
          if (typeof capability !== "object" || !("run-command" in capability)) return [];
          const { program: name, places } = capability["run-command"];
          return [[name, { name, usual: places?.[0] ?? null, chosen: program }] as const];
        }),
      ).values(),
    ],
    update: update ? offerOf(update) : null,
    movedTo: null,
  };
}

const store = (): Store => ({
  app,
  catalog,
  plugins: [...held.values()].map(view),
  offers: offered()
    .filter(({ id }) => !held.has(id))
    .map(offerOf),
});

type Args = {
  plugin: string;
  sha256: string;
  from: string;
  isEnabled: boolean;
  shown: Capability[];
  origin: string | null;
  path: string | null;
  login: Login | null;
  version: string;
  changed: () => void;
};

const later = () => new Promise((resolve) => setTimeout(resolve, ASK_MS));

const commands: Record<string, (args: Args) => void | Promise<void>> = {
  async refresh_store() {
    await later();
    catalog = { state: "read" };
    if (app.state === "unchecked") app = { ...app, state: "available", release: RELEASE };
  },
  async install_plugin({ plugin, sha256 }) {
    await later();
    const found = offered().find((made) => made.id === plugin && hashOf(made) === sha256);
    if (!found)
      throw both("the store does not offer this anymore", "このプラグインはもうストアにありません");
    held.set(plugin, { ...hold(found), ...held.get(plugin), release: found });
  },
  async sideload_plugin({ from }) {
    await later();
    if (!/^(https:\/\/|\/).+\.wasm$/.test(from)) {
      throw both(
        "not an https URL or the full path of a .wasm file",
        "https の URL か、.wasm ファイルの絶対パスを指定してください",
      );
    }
    const id = "com.example.sideloaded";
    const made = release(
      id,
      "third-party",
      "0.1.0",
      both("Sideloaded example", "ファイルから入れた例"),
      marker([reads("pitch"), encodes]),
    );
    held.set(id, hold(made, true));
  },
  async update_app({ version }) {
    if (app.state !== "available" || app.release.version !== version) {
      throw both("this update is not available", "この更新はインストールできません");
    }
    const { release: updating } = app;
    for (const percent of [null, 0, 50, 100]) {
      app = { version: app.version, state: "installing", release: updating, percent };
      storeChanged();
      // oxlint-disable-next-line no-await-in-loop
      await later();
    }
    app = { version, state: "latest" };
  },
  remove_plugin({ plugin }) {
    if (find(plugin).tier === "built-in")
      throw both(
        "a built-in plugin can only be disabled",
        "標準のプラグインは無効にできますが、削除はできません",
      );
    held.delete(plugin);
  },
  enable_plugin({ plugin, isEnabled }) {
    get(plugin).isEnabled = isEnabled;
  },
  approve_plugin({ plugin, shown }) {
    get(plugin).approved.push(...shown.map((capability) => JSON.stringify(capability)));
  },
  revoke_plugin({ plugin }) {
    get(plugin).approved = [];
  },
  set_origin({ plugin, origin }) {
    if (origin !== null && !/^http:\/\/[^/@]+:\d+\/?$/.test(origin)) {
      throw both(
        `not of the form http://<host>:<port>: "${origin}"`,
        `http://<ホスト>:<ポート> の形で入力してください："${origin}"`,
      );
    }
    Object.assign(get(plugin), { origin, user: null });
  },
  set_program({ plugin, path }) {
    if (path !== null && !/^(\/|[A-Z]:\\)/.test(path)) {
      throw both(
        "enter the full path of a program on this PC",
        "この PC にあるプログラムの絶対パスを入力してください",
      );
    }
    get(plugin).program = path;
  },
  set_login({ plugin, login }) {
    get(plugin).user = login?.user ?? null;
  },
  reload_plugin() {},
};

// Looks like the store of the Host, but downloads nothing. `changed` tells the panel.
export function runStore(command: string, args: Args, changed: () => void) {
  if (command === "store") return store();
  if (command === "watch_store") {
    storeChanged = args.changed;
    return;
  }
  const run = commands[command];
  if (!run) throw `unknown command: ${command}`;
  const finish = () => {
    storeChanged();
    changed();
  };
  const result = run(args);
  if (result) return result.then(finish);
  finish();
}

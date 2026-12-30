import type { AppStatus, Capability, Category, Offer, Plugin, Store, Surface } from "@viiiv/client";

import {
  audioExport,
  cloudCheck,
  cloudProsody,
  everywhere,
  speaker,
  subtitle,
  templates,
  timeline,
  voicevox,
  type DevPlugin,
} from "./devPlugins";

const ASK_MS = 300;
const ENGINE = "http://127.0.0.1:50021";
const RELEASE = { version: "0.1.0", notes: "A test release." };

type Release = Omit<Offer, "sha256" | "surfaces"> & { behavior: DevPlugin };
type Held = {
  release: Release;
  isSideloaded: boolean;
  isEnabled: boolean;
  approved: string[];
  origin: string;
};

const marker = (capabilities: Capability[]): DevPlugin => ({
  capabilities,
  surfaces: ["inspector"],
  render: () => [
    { id: "root", parent: null, kind: "stack", direction: "row" },
    { id: "text", parent: "root", kind: "text", text: "A test Plugin" },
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

function release(
  id: string,
  tier: Offer["tier"],
  version: string,
  name: string,
  behavior: DevPlugin,
  category: Category = "other",
): Release {
  return { id, tier, version, name, description: `About ${name}`, category, behavior };
}

const VERIFIED = "com.example.verified";
const builtIn = [
  release("viiiv.plain-speaker", "built-in", "0.1.0", "Plain Speaker", speaker, "speakers"),
  release("viiiv.timeline", "built-in", "0.1.0", "Timeline", timeline, "visuals"),
  release("viiiv.templates", "built-in", "0.1.0", "Templates", templates),
  release("viiiv.audio-export", "built-in", "0.1.0", "Audio Export", audioExport, "export"),
  release("viiiv.subtitle", "built-in", "0.1.0", "Subtitles", subtitle, "export"),
];
const official = release("viiiv.voicevox", "official", "0.1.0", "VOICEVOX", voicevox, "speakers");
const cloud = release(
  "viiiv.cloud-check",
  "official",
  "0.1.0",
  "Typo & Reading Check",
  cloudCheck,
  "writing",
);
const prosody = release(
  "viiiv.cloud-prosody",
  "official",
  "0.1.0",
  "Cloud Prosody",
  cloudProsody,
  "speakers",
);
// The newer release appears once the older one is installed.
const verified = [
  release(VERIFIED, "verified", "0.1.0", "Verified example", marker([reads("pitch")])),
  release(
    VERIFIED,
    "verified",
    "0.2.0",
    "Verified example",
    marker([reads("pitch"), reads("speed")]),
  ),
];
const everywhereElse = release(
  "com.example.everywhere",
  "verified",
  "0.1.0",
  "Everywhere example",
  everywhere,
);
const thirdParty = release(
  "com.example.third",
  "third-party",
  "0.1.0",
  "Third-party example",
  marker([]),
);

const hold = (made: Release, isSideloaded = false): Held => ({
  release: made,
  isSideloaded,
  isEnabled: true,
  approved: [],
  origin: ENGINE,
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
  if (!plugin) throw `${id} is not installed`;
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
  const first = held.has(VERIFIED) ? verified[1]! : verified[0]!;
  return [
    official,
    cloud,
    prosody,
    ...(catalog.state === "read" ? [first, everywhereElse, thirdParty] : []),
  ];
}

function view(plugin: Held): Plugin {
  const { release: made, isSideloaded, isEnabled, origin } = plugin;
  const { capabilities } = made.behavior;
  const update = offered().find(({ id, version }) => id === made.id && version > made.version);
  return {
    id: made.id,
    name: made.name,
    description: made.description,
    category: made.category,
    surfaces: made.behavior.surfaces,
    shortcuts: made.behavior.shortcuts ?? [],
    version: made.version,
    tier: made.tier,
    isSideloaded,
    isEnabled,
    approved: capabilities.filter((capability) => !isPending(plugin)(capability)),
    pending: capabilities.filter(isPending(plugin)),
    endpoints: capabilities.flatMap((capability) =>
      typeof capability === "object" && "connect-http" in capability
        ? [{ name: "engine", declared: ENGINE, origin }]
        : [],
    ),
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
    if (!found) throw "the store does not offer this anymore";
    held.set(plugin, { ...hold(found), ...held.get(plugin), release: found });
  },
  async sideload_plugin({ from }) {
    await later();
    if (!/^(https:\/\/|\/).+\.wasm$/.test(from)) {
      throw "not an https URL or the full path of a .wasm file";
    }
    const id = "com.example.sideloaded";
    const made = release(
      id,
      "third-party",
      "0.1.0",
      "Sideloaded example",
      marker([reads("pitch"), encodes]),
    );
    held.set(id, hold(made, true));
  },
  async update_app({ version }) {
    if (app.state !== "available" || app.release.version !== version) {
      throw "this update is not available";
    }
    app = { ...app, state: "installing" };
    storeChanged();
    await later();
    app = { version, state: "latest" };
  },
  remove_plugin({ plugin }) {
    if (find(plugin).tier === "built-in") throw "a built-in plugin can only be disabled";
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
    const next = origin ?? ENGINE;
    if (!/^http:\/\/[^/@]+:\d+\/?$/.test(next)) {
      throw `not of the form http://<host>:<port>: "${next}"`;
    }
    get(plugin).origin = next;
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

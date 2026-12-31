import type { Assets } from "@viiiv/client";
import { type Text } from "@viiiv/i18n";

import type { Project, Subject } from "./ipc";
import { both } from "./devText";

const DEFAULT = "default";
const DAY_MS = 86_400_000;
// A folder with this in its name has no Scripts yet.
const PLAIN = "plain";

const make = (id: string, name: Text, scripts: string[], path: string | null = null): Project => ({
  id,
  name,
  path,
  scripts,
  openedMs: null,
  isMissing: false,
});

let projects = [
  make(DEFAULT, both("Default Project", "最初のプロジェクト"), [DEFAULT, "demo-50000"]),
  { ...make("drama", "Test Project", ["Episode 1", "Episode 2"]), openedMs: Date.now() - DAY_MS },
  {
    ...make("moved", "Moved Project", [], "/somewhere/moved"),
    openedMs: Date.now() - 9 * DAY_MS,
    isMissing: true,
  },
];
let changed = () => {};

// A window of the development Host is a page, and its address says what it shows.
const shown = () => new URLSearchParams(globalThis.location?.search).get("project") ?? DEFAULT;

export function projectOf() {
  const id = shown();
  const found = projects.find((project) => project.id === id);
  if (found) return { ...found, isDefault: id === DEFAULT };
  // Another page made it, and pages share nothing.
  projects.push(make(id, id, [DEFAULT]));
  return { ...projects.at(-1)!, isDefault: false };
}

function add(id: string, name: string, path: string | null) {
  if (name === "") throw both("a Project needs a name", "プロジェクトの名前を入力してください");
  if (projects.some((project) => project.id === id))
    throw both("this Project is already there", "このプロジェクトはすでにあります");
  projects = [...projects, make(id, name, [DEFAULT], path)];
  changed();
  return id;
}

function checked(script: string) {
  if (script === "" || /^[. ]|[/\\]/.test(script))
    throw both(
      "a Script needs a name that can be a folder",
      "台本の名前は、フォルダー名に使えるものにしてください",
    );
  if (projectOf().scripts.includes(script))
    throw both("there is a Script of this name already", "同じ名前の台本がすでにあります");
  return script;
}

function setScripts(scripts: string[]) {
  const { id } = projectOf();
  projects = projects.map((project) => (project.id === id ? { ...project, scripts } : project));
  changed();
}

// Null takes the Script away.
export function renameScript(script: string, to: string | null) {
  const others = projectOf().scripts.filter((it) => it !== script);
  setScripts(to === null ? others : [...others, checked(to)]);
}

type Args = {
  name: string;
  path: string;
  canMake: boolean;
  project: string;
  script: string;
  changed: () => void;
};

// Sound of silence, and one pixel.
const FILES: Record<string, string> = {
  "assets/Door.wav": "UklGRiwAAABXQVZFZm10IBAAAAABAAEAQB8AAIA+AAACABAAZGF0YQgAAAAAAAAAAAAAAA==",
  "assets/Rain.wav": "UklGRiwAAABXQVZFZm10IBAAAAABAAEAQB8AAIA+AAACABAAZGF0YQgAAAAAAAAAAAAAAA==",
  "assets/faces/Test face.png":
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==",
};

const decode = (base64: string) =>
  Uint8Array.from(atob(base64), (byte) => byte.codePointAt(0)!).buffer;

const assets = (): Assets => ({
  isCut: false,
  files: projectOf().isDefault
    ? Object.entries(FILES).map(([path, base64]) => ({
        path,
        media: path.endsWith(".wav") ? "audio" : "image",
        bytes: decode(base64).byteLength,
        editedMs: Date.now() - DAY_MS,
      }))
    : [],
});

const commands: Record<string, (args: Args) => unknown> = {
  assets,
  asset({ path }) {
    if (!FILES[path]) throw both("this file does not exist", "このファイルはありません");
    return decode(FILES[path]);
  },
  open_project_folder() {},
  open_exports_folder() {
    throw both("The development Host writes no files", "開発用のホストはファイルを書き出しません");
  },
  projects() {
    projectOf();
    return projects;
  },
  watch_projects(args) {
    changed = args.changed;
  },
  create_project: ({ name }) => add(name.toLowerCase().replaceAll(/[^a-z0-9]+/g, "-"), name, null),
  register_project({ path, canMake }) {
    const name = path.split("/").at(-1) ?? "";
    if (!path.startsWith("/"))
      throw both("not the full path of a folder", "フォルダーは絶対パスで指定してください");
    if (name.includes(PLAIN) && !canMake)
      throw both(
        "this folder is not a Project yet",
        "このフォルダーはまだプロジェクトではありません",
      );
    return add(name.toLowerCase(), name, path);
  },
  relocate_project({ project, path }) {
    if (!path.startsWith("/"))
      throw both("not the full path of a folder", "フォルダーは絶対パスで指定してください");
    if (path.includes(PLAIN))
      throw both(
        "this folder is not a Project yet",
        "このフォルダーはまだプロジェクトではありません",
      );
    projects = projects.map((it) =>
      it.id === project ? { ...it, path, isMissing: false, scripts: [DEFAULT] } : it,
    );
    changed();
  },
  rename_project({ project, name }) {
    if (name.trim() === "")
      throw both(
        "a Project needs a name of up to 60 characters",
        "プロジェクトの名前は 1〜60 文字にしてください",
      );
    projects = projects.map((it) => (it.id === project ? { ...it, name: name.trim() } : it));
    changed();
  },
  unregister_project({ project }) {
    projects = projects.filter(({ id }) => id !== project);
    changed();
  },
  open_project({ project }) {
    globalThis.open(`?project=${encodeURIComponent(project)}`);
  },
  create_script({ script }) {
    setScripts([...projectOf().scripts, checked(script)]);
  },
};

export function runProjects(command: string, args: Record<string, unknown> | undefined) {
  const run = commands[command];
  return run && Promise.resolve(run(args as Args)).then((result) => result ?? null);
}

export function subjectOfProject(): Subject {
  const { id } = projectOf();
  projects = projects.map((it) => (it.id === id ? { ...it, openedMs: Date.now() } : it));
  return { type: "project", id };
}

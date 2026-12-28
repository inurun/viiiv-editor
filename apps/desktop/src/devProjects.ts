import type { Project, Subject } from "./ipc";

const DEFAULT = "default";

const make = (
  id: string,
  name: string,
  scripts: string[],
  path: string | null = null,
): Project => ({
  id,
  name,
  path,
  scripts,
});

let projects = [
  make(DEFAULT, "既定の Project", [DEFAULT, "demo-50000"]),
  make("drama", "開発用の Project", ["第1話", "第2話"]),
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
  if (name === "") throw "a Project needs a name";
  if (projects.some((project) => project.id === id)) throw "this Project is already there";
  projects = [...projects, make(id, name, [DEFAULT], path)];
  changed();
  return id;
}

type Args = { name: string; path: string; project: string; script: string; changed: () => void };

const commands: Record<string, (args: Args) => unknown> = {
  projects() {
    projectOf();
    return projects;
  },
  watch_projects(args) {
    changed = args.changed;
  },
  create_project: ({ name }) => add(name.toLowerCase().replaceAll(/[^a-z0-9]+/g, "-"), name, null),
  register_project({ path }) {
    const name = path.split("/").at(-1) ?? "";
    if (!path.startsWith("/")) throw "not the full path of a folder";
    return add(name.toLowerCase(), name, path);
  },
  unregister_project({ project }) {
    projects = projects.filter(({ id }) => id !== project);
    changed();
  },
  open_project({ project }) {
    globalThis.open(`?project=${encodeURIComponent(project)}`);
  },
  create_script({ script }) {
    const { id, scripts } = projectOf();
    if (script === "" || /^[. ]|[/\\]/.test(script))
      throw "a Script needs a name that can be a folder";
    if (scripts.includes(script)) throw "this Script is already there";
    projects = projects.map((project) =>
      project.id === id ? { ...project, scripts: [...scripts, script] } : project,
    );
    changed();
  },
};

export function runProjects(command: string, args: Record<string, unknown> | undefined) {
  const run = commands[command];
  return run && Promise.resolve(run(args as Args)).then((result) => result ?? null);
}

export const subjectOfProject = (): Subject => ({ type: "project", id: shown() });

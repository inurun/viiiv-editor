import type { Words } from "@viiiv/i18n";

import type { Capability, Plugin } from "./store.ts";

type Command = Extract<Capability, { "run-command": unknown }>["run-command"];
// What a person has changed.
type Chosen = Pick<Plugin, "endpoints" | "programs">;
type Connection = Extract<Capability, { "connect-http": unknown }>["connect-http"];

export const runsCommand = (capabilities: readonly Capability[]) =>
  capabilities.some((capability) => typeof capability === "object" && "run-command" in capability);

const showArgs = ({ access }: Words, { args, folder }: Command) =>
  args.map((arg) => {
    if (arg === "path" || arg === "output") return `<${access.folders[folder]}>`;
    // Quotes show where an argument with spaces ends.
    if ("literal" in arg) return JSON.stringify(arg.literal);
    if ("text" in arg) return `${arg.text}<${access.anyText}>`;
    return `<${access.oneOf(arg.choice.map((choice) => JSON.stringify(choice)))}>`;
  });

const programOf = ({ program }: Command, { programs }: Chosen) =>
  programs.find(({ name }) => name === program)?.chosen ?? program;

const pathsOf = ({ routes }: Connection) =>
  routes.map(({ method, path }) => `${method} ${path}`).join(", ");

const originOf = ({ name, origin }: Connection, { endpoints }: Chosen) =>
  endpoints.find((endpoint) => endpoint.name === name)?.origin ?? origin;

const withLogin = ({ access }: Words, { has_login }: Connection, text: string) =>
  has_login ? access.withLogin(text) : text;

// The same in three parts, which a list shows apart.
export function partsOf(t: Words, capability: Capability, chosen: Chosen) {
  const { access } = t;
  if (typeof capability === "string") {
    return capability === "read-voices"
      ? { verb: access.read, target: access.voices, detail: "" }
      : { verb: access.write, target: access.settings, detail: "" };
  }
  if ("read-ext" in capability) {
    return { verb: access.read, target: access.dataOf(capability["read-ext"]), detail: "" };
  }
  if ("call-cloud" in capability) {
    const detail = access.cloudDetail(capability["call-cloud"].join(", "));
    return { verb: access.send, target: access.cloud, detail };
  }
  if ("run-command" in capability) {
    const command = capability["run-command"];
    const target = programOf(command, chosen);
    const places = target === command.program ? (command.places ?? []) : [];
    const notes = [
      ...(target === command.program ? [] : [access.wasProgram(command.program)]),
      ...(places.length > 0 ? [access.placesOf(places)] : []),
    ];
    return { verb: access.run, target, detail: [...notes, ...showArgs(t, command)].join(" ") };
  }
  const connection = capability["connect-http"];
  const origin = originOf(connection, chosen);
  const was = origin === connection.origin ? "" : access.was(connection.origin);
  return {
    verb: access.connect,
    target: origin.replace(/^https?:\/\//, ""),
    detail: withLogin(t, connection, `${was}${pathsOf(connection)}`),
  };
}

export function describe(t: Words, capability: Capability, chosen: Chosen) {
  const { access } = t;
  if (capability === "read-voices") return access.readVoices;
  if (capability === "manage-settings") return access.manageSettings;
  if ("read-ext" in capability) return access.readData(capability["read-ext"]);
  if ("call-cloud" in capability) return access.callCloud(capability["call-cloud"].join(", "));
  if ("run-command" in capability) {
    const { target, detail } = partsOf(t, capability, chosen);
    return access.runCommand([target, detail].filter(Boolean).join(" "));
  }
  const connection = capability["connect-http"];
  const [origin, paths] = [originOf(connection, chosen), pathsOf(connection)];
  const text =
    origin === connection.origin
      ? access.connectTo(origin, paths)
      : access.connectToChanged(origin, connection.origin, paths);
  return withLogin(t, connection, text);
}

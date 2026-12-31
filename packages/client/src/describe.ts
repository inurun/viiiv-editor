import type { Words } from "@viiiv/i18n";

import type { Capability, Endpoint } from "./store.ts";

type Command = Extract<Capability, { "run-command": unknown }>["run-command"];
type Connection = Extract<Capability, { "connect-http": unknown }>["connect-http"];

export const runsCommand = (capabilities: readonly Capability[]) =>
  capabilities.some((capability) => typeof capability === "object" && "run-command" in capability);

const showArgs = ({ access }: Words, { args, folder }: Command) =>
  args.map((arg) => {
    if (arg === "path") return `<${access.folders[folder]}>`;
    // Quotes show where an argument with spaces ends.
    if ("literal" in arg) return JSON.stringify(arg.literal);
    return `<${access.oneOf(arg.choice.map((choice) => JSON.stringify(choice)))}>`;
  });

const pathsOf = ({ routes }: Connection) =>
  routes.map(({ method, path }) => `${method} ${path}`).join(", ");

const originOf = ({ name, origin }: Connection, endpoints: readonly Endpoint[]) =>
  endpoints.find((endpoint) => endpoint.name === name)?.origin ?? origin;

const withLogin = ({ access }: Words, { has_login }: Connection, text: string) =>
  has_login ? access.withLogin(text) : text;

// The same in three parts, which a list shows apart.
export function partsOf(t: Words, capability: Capability, endpoints: readonly Endpoint[]) {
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
    return { verb: access.run, target: command.program, detail: showArgs(t, command).join(" ") };
  }
  const connection = capability["connect-http"];
  const origin = originOf(connection, endpoints);
  const was = origin === connection.origin ? "" : access.was(connection.origin);
  return {
    verb: access.connect,
    target: origin.replace(/^https?:\/\//, ""),
    detail: withLogin(t, connection, `${was}${pathsOf(connection)}`),
  };
}

export function describe(t: Words, capability: Capability, endpoints: readonly Endpoint[]) {
  const { access } = t;
  if (capability === "read-voices") return access.readVoices;
  if (capability === "manage-settings") return access.manageSettings;
  if ("read-ext" in capability) return access.readData(capability["read-ext"]);
  if ("call-cloud" in capability) return access.callCloud(capability["call-cloud"].join(", "));
  if ("run-command" in capability) {
    const command = capability["run-command"];
    return access.runCommand([command.program, ...showArgs(t, command)].join(" "));
  }
  const connection = capability["connect-http"];
  const [origin, paths] = [originOf(connection, endpoints), pathsOf(connection)];
  const text =
    origin === connection.origin
      ? access.connectTo(origin, paths)
      : access.connectToChanged(origin, connection.origin, paths);
  return withLogin(t, connection, text);
}

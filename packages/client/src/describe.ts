import type { Capability, Endpoint } from "./store.ts";

export const plural = (count: number, noun: string) => `${count} ${noun}${count === 1 ? "" : "s"}`;

const FOLDERS = {
  artifacts: "a file in the Plugin’s own folder of the Project",
  "plugin-data": "a file in the Plugin’s own folder on this PC",
};

export const COMMAND_WARNING =
  "Programs can do anything you can on this PC. Allow this only if you trust both the author and the program.";

export const runsCommand = (capabilities: readonly Capability[]) =>
  capabilities.some((capability) => typeof capability === "object" && "run-command" in capability);

const CLOUD_TARGET = "text of this Script to the viiiv Cloud with your account";
const CLOUD_GUESTS = "Guests who can edit this Script can use it too";

const PLAIN = {
  "manage-settings": "Read and change the settings of every Plugin in this Script",
  "read-voices": "Read audio made by other Plugins",
};

// The same in three parts, which a list shows apart.
export function partsOf(capability: Capability, endpoints: readonly Endpoint[]) {
  if (typeof capability === "string") {
    return capability === "read-voices"
      ? { verb: "Read", target: "Audio made by other Plugins", detail: "" }
      : { verb: "Change", target: "Settings of every Plugin in this Script", detail: "" };
  }
  if ("read-ext" in capability) {
    return { verb: "Read", target: `Data of ${capability["read-ext"]}`, detail: "" };
  }
  if ("call-cloud" in capability) {
    const paths = capability["call-cloud"].join(", ");
    return { verb: "Send", target: CLOUD_TARGET, detail: `${CLOUD_GUESTS}. ${paths}` };
  }
  const whole = describe(capability, endpoints);
  if ("run-command" in capability) {
    const { program } = capability["run-command"];
    return { verb: "Run", target: program, detail: whole.slice(`Run ${program}`.length).trim() };
  }
  const { name, origin: declared, routes } = capability["connect-http"];
  const origin = endpoints.find((endpoint) => endpoint.name === name)?.origin ?? declared;
  const was = origin === declared ? "" : `Was ${declared}. `;
  const paths = routes.map(({ method, path }) => `${method} ${path}`).join(", ");
  return { verb: "Connect", target: origin.replace(/^https?:\/\//, ""), detail: `${was}${paths}` };
}

export function describe(capability: Capability, endpoints: readonly Endpoint[]) {
  if (typeof capability === "string") return PLAIN[capability];
  if ("read-ext" in capability) return `Read data of ${capability["read-ext"]}`;
  if ("call-cloud" in capability) {
    return `Send ${CLOUD_TARGET} (${capability["call-cloud"].join(", ")}). ${CLOUD_GUESTS}`;
  }
  if ("run-command" in capability) {
    const { program, args, folder } = capability["run-command"];
    const shown = args.map((arg) => {
      if (arg === "path") return `<${FOLDERS[folder]}>`;
      // Quotes show where an argument with spaces ends.
      if ("literal" in arg) return JSON.stringify(arg.literal);
      return `<${arg.choice.map((choice) => JSON.stringify(choice)).join(" or ")}>`;
    });
    return `Run ${[program, ...shown].join(" ")}`;
  }
  const { name, origin: declared, routes } = capability["connect-http"];
  const origin = endpoints.find((endpoint) => endpoint.name === name)?.origin ?? declared;
  const target = origin === declared ? origin : `${origin} (was ${declared})`;
  const paths = routes.map(({ method, path }) => `${method} ${path}`);
  return `Connect to ${target} (${paths.join(", ")})`;
}

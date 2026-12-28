import type { Capability, Endpoint } from "./store.ts";

const FOLDERS = {
  artifacts: "Project 内の Plugin 専用フォルダ",
  "plugin-data": "この PC の Plugin 専用フォルダ",
};

export function describe(capability: Capability, endpoints: readonly Endpoint[]) {
  if ("read-ext" in capability) return `${capability["read-ext"]} のデータを読む`;
  if ("run-command" in capability) {
    const { program, args, folder } = capability["run-command"];
    const shown = args.map((arg) => {
      if (arg === "path") return "<フォルダ内のファイル>";
      // Quotes show where an argument with spaces ends.
      if ("literal" in arg) return JSON.stringify(arg.literal);
      return `<${arg.choice.map((choice) => JSON.stringify(choice)).join(" か ")}>`;
    });
    return `${FOLDERS[folder]}で実行する：${[program, ...shown].join(" ")}`;
  }
  const { name, origin: declared, routes } = capability["connect-http"];
  const origin = endpoints.find((endpoint) => endpoint.name === name)?.origin ?? declared;
  const target = origin === declared ? origin : `${origin}（変更前は ${declared}）`;
  const paths = routes.map(({ method, path }) => `${method} ${path}`);
  return `${target} と通信する（${paths.join("、")}）`;
}

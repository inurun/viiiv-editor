import type { Capability, Endpoint } from "./store.ts";

const FOLDERS = {
  artifacts: "Project 内の Plugin 専用フォルダのファイル",
  "plugin-data": "この PC の Plugin 専用フォルダのファイル",
};

export const COMMAND_WARNING =
  "外部プログラムは viiiv の制限を受けず、この PC のファイルの読み書きや通信など、あなたと同じことができます。Plugin の作者とプログラムの両方を信頼できるときだけ許可してください。";

export const runsCommand = (capabilities: readonly Capability[]) =>
  capabilities.some((capability) => typeof capability === "object" && "run-command" in capability);

const PLAIN = {
  "manage-settings": "すべての Plugin の、この Script の設定を読み書きする",
  "read-voices": "ほかの Plugin が作った音声を読む",
};

export function describe(capability: Capability, endpoints: readonly Endpoint[]) {
  if (typeof capability === "string") return PLAIN[capability];
  if ("read-ext" in capability) return `${capability["read-ext"]} のデータを読む`;
  if ("run-command" in capability) {
    const { program, args, folder } = capability["run-command"];
    const shown = args.map((arg) => {
      if (arg === "path") return `<${FOLDERS[folder]}>`;
      // Quotes show where an argument with spaces ends.
      if ("literal" in arg) return JSON.stringify(arg.literal);
      return `<${arg.choice.map((choice) => JSON.stringify(choice)).join(" か ")}>`;
    });
    return `外部プログラムを実行する：${[program, ...shown].join(" ")}`;
  }
  const { name, origin: declared, routes } = capability["connect-http"];
  const origin = endpoints.find((endpoint) => endpoint.name === name)?.origin ?? declared;
  const target = origin === declared ? origin : `${origin}（変更前は ${declared}）`;
  const paths = routes.map(({ method, path }) => `${method} ${path}`);
  return `${target} と通信する（${paths.join("、")}）`;
}

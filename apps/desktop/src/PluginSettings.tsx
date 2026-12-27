import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";

import { ipc, type Capability, type Plugin } from "./ipc";

const TIERS = {
  "built-in": "標準",
  official: "公式",
  verified: "確認済み",
  "third-party": "第三者",
};

const PLUGINS = ["plugins"];

export const usePlugins = () => useQuery({ queryKey: PLUGINS, queryFn: ipc.plugins }).data ?? [];

function useDecision(reload: () => void) {
  const queries = useQueryClient();
  return useMutation({
    mutationFn: (decide: () => Promise<void>) => decide(),
    onSuccess: () => {
      reload();
      return queries.invalidateQueries({ queryKey: PLUGINS });
    },
  });
}

function describe(capability: Capability) {
  if ("read-ext" in capability) return `${capability["read-ext"]} のデータを読む`;
  if ("run-command" in capability) return `${capability["run-command"].program} を実行する`;
  const { origin, routes } = capability["connect-http"];
  const paths = routes.map(({ method, path }) => `${method} ${path}`);
  return `${origin} と通信する（${paths.join("、")}）`;
}

export function Approval({ plugin, reload }: { plugin: Plugin; reload: () => void }) {
  const decision = useDecision(reload);
  if (plugin.pending.length === 0) return null;
  return (
    <div className="approval">
      <p>次の許可が必要です。</p>
      <ul>
        {plugin.pending.map((capability) => (
          <li key={JSON.stringify(capability)}>{describe(capability)}</li>
        ))}
      </ul>
      <button
        onClick={() => decision.mutate(() => ipc.approvePlugin(plugin.id, plugin.pending))}
        type="button"
      >
        許可する
      </button>
      {decision.error && <p role="alert">{String(decision.error)}</p>}
    </div>
  );
}

export function PluginSettings({ reload }: { reload: () => void }) {
  const plugins = usePlugins();
  return (
    <details>
      <summary>Plugin</summary>
      {plugins.map((plugin) => (
        <Setting key={plugin.id} plugin={plugin} reload={reload} />
      ))}
    </details>
  );
}

function Setting({ plugin, reload }: { plugin: Plugin; reload: () => void }) {
  const decision = useDecision(reload);
  const { id, tier, version, isEnabled, approved, endpoints } = plugin;
  return (
    <section>
      <h2>
        {id} {version}（{TIERS[tier]}）
      </h2>
      {tier !== "built-in" && (
        <button
          onClick={() => decision.mutate(() => ipc.enablePlugin(id, !isEnabled))}
          type="button"
        >
          {isEnabled ? "外す" : "入れる"}
        </button>
      )}
      {approved.length > 0 && (
        <button onClick={() => decision.mutate(() => ipc.revokePlugin(id))} type="button">
          許可を取り消す
        </button>
      )}
      {isEnabled &&
        endpoints.map(({ name, origin, declared }) => (
          <form
            // An uncontrolled field shows the origin that the Host made of the input.
            key={`${name} ${origin}`}
            onSubmit={(event) => {
              event.preventDefault();
              const input = String(new FormData(event.currentTarget).get("origin")).trim();
              decision.mutate(() => ipc.setOrigin(id, name, input === "" ? null : input));
            }}
          >
            <label>
              接続先（{name}）
              <input defaultValue={origin} name="origin" placeholder={declared} />
            </label>
            <button type="submit">変更</button>
          </form>
        ))}
      {decision.error && <p role="alert">{String(decision.error)}</p>}
    </section>
  );
}

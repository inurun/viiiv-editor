import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  APP_UPDATE_NOTE,
  byTier,
  COMMAND_WARNING,
  describe,
  describeApp,
  describeCatalog,
  describeMove,
  REMOVAL_NOTE,
  runsCommand,
  THIRD_PARTY_WARNING,
  TIERS,
  tierOf,
  type AppStatus,
  type Offer,
  type Plugin,
} from "@viiiv/client";
import { useEffect, useState } from "react";

import { ipc, manager } from "./ipc";

const STORE = ["store"];

export const useStore = () => useQuery({ queryKey: STORE, queryFn: ipc.store }).data;

const useAction = () => useMutation({ mutationFn: (run: () => Promise<void>) => run() });

type Action = ReturnType<typeof useAction>;

const Failure = ({ action }: { action: Action }) =>
  action.error && <p role="alert">{String(action.error)}</p>;

export function StoreView() {
  const queries = useQueryClient();
  const store = useStore();
  const refresh = useAction();

  useEffect(() => {
    void ipc.watchStore(() => void queries.invalidateQueries({ queryKey: STORE }));
  }, [queries]);

  if (!store) return null;
  const { app, plugins, offers, catalog } = store;
  const pending = plugins.filter((plugin) => plugin.isEnabled && plugin.pending.length > 0).length;

  return (
    <details
      onToggle={({ currentTarget }) => {
        // Nothing is asked before a person looks.
        if (currentTarget.open && catalog.state === "unread") refresh.mutate(manager.refresh);
      }}
    >
      <summary>
        Plugin ストアと更新
        {pending > 0 && `（許可待ち ${pending}）`}
      </summary>
      <button
        disabled={refresh.isPending}
        onClick={() => refresh.mutate(manager.refresh)}
        type="button"
      >
        {refresh.isPending ? "確認しています…" : "更新を確認"}
      </button>
      <Failure action={refresh} />
      <AppSection app={app} />
      <h2>入っている Plugin</h2>
      {plugins.map((plugin) => (
        <Installed key={plugin.id} plugin={plugin} />
      ))}
      <h2>入れられる Plugin</h2>
      <p>{describeCatalog(catalog)}</p>
      {byTier(offers).map((group) => (
        <section aria-label={TIERS[group.tier]} key={group.tier}>
          <h3>{TIERS[group.tier]}</h3>
          {group.offers.map((offer) => (
            <OfferView key={offer.id} offer={offer} />
          ))}
        </section>
      ))}
      <Sideload />
    </details>
  );
}

function AppSection({ app }: { app: AppStatus }) {
  const update = useAction();
  return (
    <section aria-label="viiiv 本体">
      <h2>viiiv {app.version}</h2>
      <p>{describeApp(app)}</p>
      {app.state === "available" && (
        <>
          {app.release.notes !== "" && <pre>{app.release.notes}</pre>}
          <Confirm
            isBusy={update.isPending}
            label={`${app.release.version} に更新`}
            note={APP_UPDATE_NOTE}
            run={() => update.mutate(() => manager.updateApp(app.release.version))}
          />
        </>
      )}
      <Failure action={update} />
    </section>
  );
}

// Tells what is about to happen before it does.
function Confirm({
  label,
  note,
  isBusy,
  run,
}: {
  label: string;
  note: string;
  isBusy: boolean;
  run: () => void;
}) {
  const [isAsking, setIsAsking] = useState(false);
  if (!isAsking) {
    return (
      <button disabled={isBusy} onClick={() => setIsAsking(true)} type="button">
        {isBusy ? "処理しています…" : label}
      </button>
    );
  }
  return (
    <div aria-label={label} className="approval" role="group">
      <p>{note}</p>
      <button
        onClick={() => {
          setIsAsking(false);
          run();
        }}
        type="button"
      >
        {label}（実行）
      </button>
      <button onClick={() => setIsAsking(false)} type="button">
        やめる
      </button>
    </div>
  );
}

function InstallButton({ offer, label }: { offer: Offer; label: string }) {
  const install = useAction();
  const run = () => install.mutate(() => manager.install(offer));
  return (
    <>
      {offer.tier === "third-party" ? (
        <Confirm isBusy={install.isPending} label={label} note={THIRD_PARTY_WARNING} run={run} />
      ) : (
        <button disabled={install.isPending} onClick={run} type="button">
          {install.isPending ? "処理しています…" : label}
        </button>
      )}
      <Failure action={install} />
    </>
  );
}

function OfferView({ offer }: { offer: Offer }) {
  const { id, name, version, description } = offer;
  return (
    <section>
      <h3>
        {name} {version}
      </h3>
      <p>
        {id}
        <br />
        {description}
      </p>
      <InstallButton label="入れる" offer={offer} />
    </section>
  );
}

function Sideload() {
  const [from, setFrom] = useState("");
  const install = useAction();
  return (
    <section aria-label="ストア外から入れる">
      <h2>ストア外から入れる</h2>
      <input
        aria-label="Plugin の場所"
        onChange={(event) => setFrom(event.target.value)}
        placeholder="https://… か、この PC の .wasm のフルパス"
        value={from}
      />
      {from.trim() !== "" && (
        <Confirm
          isBusy={install.isPending}
          label="ストア外から入れる"
          note={THIRD_PARTY_WARNING}
          run={() => install.mutate(() => manager.sideload(from), { onSuccess: () => setFrom("") })}
        />
      )}
      <Failure action={install} />
    </section>
  );
}

export function Approval({ plugin }: { plugin: Plugin }) {
  const approve = useAction();
  if (plugin.pending.length === 0) return null;
  return (
    <div className="approval">
      <p>次の許可が必要です。</p>
      <ul>
        {plugin.pending.map((capability) => (
          <li key={JSON.stringify(capability)}>{describe(capability, plugin.endpoints)}</li>
        ))}
      </ul>
      {runsCommand(plugin.pending) && <p role="alert">{COMMAND_WARNING}</p>}
      <button
        onClick={() => approve.mutate(() => manager.approve(plugin.id, plugin.pending))}
        type="button"
      >
        許可する
      </button>
      <Failure action={approve} />
    </div>
  );
}

function Installed({ plugin }: { plugin: Plugin }) {
  const change = useAction();
  const { id, tier, version, isEnabled, approved, endpoints, update, movedTo } = plugin;
  return (
    <section aria-label={id}>
      <h3>
        {id} {version}（{tierOf(plugin)}）
      </h3>
      <button onClick={() => change.mutate(() => manager.enable(id, !isEnabled))} type="button">
        {isEnabled ? "無効にする" : "有効にする"}
      </button>
      {tier !== "built-in" && (
        <Confirm
          isBusy={change.isPending}
          label="削除"
          note={REMOVAL_NOTE}
          run={() => change.mutate(() => manager.remove(id))}
        />
      )}
      {update && <InstallButton label={`${update.version} に更新`} offer={update} />}
      {movedTo && <p>{describeMove(movedTo)}</p>}
      {isEnabled && <Approval plugin={plugin} />}
      {approved.length > 0 && (
        <button onClick={() => change.mutate(() => manager.revoke(id))} type="button">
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
              change.mutate(() => manager.setOrigin(id, name, input === "" ? null : input));
            }}
          >
            <label>
              接続先（{name}）
              <input defaultValue={origin} name="origin" placeholder={declared} />
            </label>
            <button type="submit">変更</button>
          </form>
        ))}
      <Failure action={change} />
    </section>
  );
}

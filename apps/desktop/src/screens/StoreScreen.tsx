import { ArrowClockwiseIcon } from "@phosphor-icons/react/dist/csr/ArrowClockwise";
import { CaretLeftIcon } from "@phosphor-icons/react/dist/csr/CaretLeft";
import {
  byTier,
  describeCatalog,
  THIRD_PARTY_WARNING,
  TIERS,
  tierOf,
  useValue,
  type Offer,
  type Tier,
} from "@viiiv/client";
import { useEffect, useEffectEvent, useState } from "react";

import { useAction } from "../action";
import { useHost } from "../host";
import { AccessDialog } from "../plugin/AccessReview";
import { Button, IconButton } from "../ui/Button";
import { Confirm, Dialog } from "../ui/Dialog";
import { TextField } from "../ui/Field";
import { EmptyState, ErrorText } from "../ui/Notice";
import { Choice } from "../ui/ToggleGroup";
import { PluginArt } from "./PluginArt";

const FILTERS: { value: Tier | "all"; label: string }[] = [
  { value: "all", label: "All" },
  { value: "official", label: TIERS.official },
  { value: "verified", label: TIERS.verified },
  { value: "third-party", label: TIERS["third-party"] },
];

export const isAbout = (
  { id, name, description }: Pick<Offer, "id" | "name" | "description">,
  query: string,
) => `${name} ${id} ${description}`.toLowerCase().includes(query.toLowerCase());

export function StoreScreen({ query }: { query: string }) {
  const { store: source, manager } = useHost();
  const store = useValue(source);
  const refresh = useAction();
  const [tier, setTier] = useState<Tier | "all">("all");
  const [shown, setShown] = useState<string | null>(null);
  const [installed, setInstalled] = useState<string | null>(null);
  // The plugins from before one came from outside, whose id nobody knows.
  const [known, setKnown] = useState<ReadonlySet<string> | null>(null);
  const [isSideloading, setIsSideloading] = useState(false);

  const isUnread = store?.catalog.state === "unread";
  const ask = useEffectEvent(() => refresh.mutate(manager.refresh));
  // Nothing is asked before a person looks.
  useEffect(() => {
    if (isUnread) ask();
  }, [isUnread]);

  if (!store) return <EmptyState title="Only an owner of the PC can add Plugins" />;
  const offer = store.offers.find(({ id }) => id === shown);
  const asking = store.plugins.find(
    ({ id, pending }) => pending.length > 0 && (id === installed || (known && !known.has(id))),
  );
  function finishAsking() {
    setInstalled(null);
    setKnown(null);
  }
  const added = store.plugins.filter(
    (it) => it.tier !== "built-in" && (tier === "all" || it.tier === tier) && isAbout(it, query),
  );
  const access = asking && !isSideloading && (
    <AccessDialog isOpen onOpenChange={finishAsking} plugin={asking} />
  );
  if (offer) {
    return (
      <OfferDetail
        back={() => setShown(null)}
        offer={offer}
        onInstalled={() => setInstalled(offer.id)}
      />
    );
  }

  const found = store.offers.filter(
    (it) => (tier === "all" || it.tier === tier) && isAbout(it, query),
  );
  return (
    <>
      {access}
      <div className="title">
        <Choice label="Category" onChange={setTier} options={FILTERS} value={tier} />
        <span className="note end">{describeCatalog(store.catalog)}</span>
        <IconButton
          disabled={refresh.isPending}
          label="Refresh"
          onClick={() => refresh.mutate(manager.refresh)}
        >
          <ArrowClockwiseIcon />
        </IconButton>
        <Dialog
          isOpen={isSideloading}
          onOpenChange={setIsSideloading}
          title="Install from file or URL"
          trigger={<Button look="quiet">Install from file or URL</Button>}
        >
          <Sideload
            onInstalled={() => setIsSideloading(false)}
            onStart={() => setKnown(new Set(store.plugins.map(({ id }) => id)))}
          />
        </Dialog>
      </div>
      <ErrorText error={refresh.error} />
      {found.length === 0 && added.length === 0 && <EmptyState title="No Plugins found" />}
      {byTier(found).map((group) => (
        <section aria-label={TIERS[group.tier]} key={group.tier}>
          <h2>{TIERS[group.tier]}</h2>
          <div className="cards">
            {group.offers.map((it) => (
              <article aria-label={it.id} key={it.id}>
                <button aria-label={it.name} onClick={() => setShown(it.id)} type="button">
                  <PluginArt name={it.name} size="card" />
                </button>
                <div className="title">
                  <div className="grow">
                    <strong>{it.name}</strong>
                    <p className="note">
                      {it.description} · {TIERS[it.tier]}
                    </p>
                  </div>
                  <InstallButton
                    label="Install"
                    offer={it}
                    onInstalled={() => setInstalled(it.id)}
                  />
                </div>
              </article>
            ))}
          </div>
        </section>
      ))}
      {added.length > 0 && (
        <section aria-label="Installed">
          <h2>Installed</h2>
          <div className="cards">
            {added.map((it) => (
              <article aria-label={it.id} key={it.id}>
                <PluginArt name={it.name} size="card" />
                <div className="title">
                  <div className="grow">
                    <strong>{it.name}</strong>
                    <p className="note">
                      {it.description} · {tierOf(it)}
                    </p>
                  </div>
                  <Button disabled>Installed</Button>
                </div>
              </article>
            ))}
          </div>
        </section>
      )}
    </>
  );
}

const OfferDetail = ({
  offer,
  back,
  onInstalled,
}: {
  offer: Offer;
  back: () => void;
  onInstalled: () => void;
}) => (
  <article aria-label={offer.id}>
    <Button look="quiet" onClick={back}>
      <CaretLeftIcon />
      Store
    </Button>
    <PluginArt name={offer.name} size="large" />
    <div className="title">
      <div className="grow">
        <h2>{offer.name}</h2>
        <p className="note">
          {offer.description} · {TIERS[offer.tier]}
        </p>
      </div>
      <InstallButton label="Install" look="strong" offer={offer} onInstalled={onInstalled} />
    </div>
    <ul className="box">
      {[
        ["Version", offer.version],
        ["ID", offer.id],
        ["SHA-256", offer.sha256],
      ].map(([name, value]) => (
        <li key={name}>
          <span className="grow">{name}</span>
          <span className="note">{value}</span>
        </li>
      ))}
    </ul>
    <p className="note">You can review its access after you install it.</p>
  </article>
);

export function InstallButton({
  offer,
  label,
  look,
  onInstalled,
}: {
  offer: Offer;
  label: string;
  look?: "strong";
  onInstalled?: () => void;
}) {
  const { manager } = useHost();
  const install = useAction();
  const run = () => install.mutate(() => manager.install(offer), { onSuccess: onInstalled });
  return (
    <>
      {offer.tier === "third-party" ? (
        <Confirm isBusy={install.isPending} label={label} note={THIRD_PARTY_WARNING} run={run} />
      ) : (
        <Button disabled={install.isPending} look={look} onClick={run}>
          {install.isPending ? "Working…" : label}
        </Button>
      )}
      <ErrorText error={install.error} />
    </>
  );
}

function Sideload({ onStart, onInstalled }: { onStart: () => void; onInstalled: () => void }) {
  const { manager } = useHost();
  const [from, setFrom] = useState("");
  const install = useAction();

  function run() {
    onStart();
    install.mutate(() => manager.sideload(from), { onSuccess: onInstalled });
  }

  return (
    <>
      <TextField
        label="File or URL"
        onValueChange={setFrom}
        placeholder="https://… or the full path of a .wasm file on the PC"
        value={from}
      />
      <p className="warning">{THIRD_PARTY_WARNING}</p>
      <ErrorText error={install.error} />
      <div className="actions">
        <Button disabled={from.trim() === "" || install.isPending} look="strong" onClick={run}>
          {install.isPending ? "Working…" : "Install"}
        </Button>
      </div>
    </>
  );
}

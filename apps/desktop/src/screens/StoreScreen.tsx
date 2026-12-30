import { ArrowClockwiseIcon } from "@phosphor-icons/react/dist/csr/ArrowClockwise";
import { CaretLeftIcon } from "@phosphor-icons/react/dist/csr/CaretLeft";
import {
  byCategory,
  CATEGORIES,
  describeCatalog,
  tierOf,
  useValue,
  type Category,
  type Offer,
  type Plugin,
  type Surface,
} from "@viiiv/client";
import { useWords, type Words } from "@viiiv/i18n";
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

export const labelsOf = (t: Words, surfaces: readonly Surface[]) =>
  t.list(surfaces.map((surface) => t.surfaces[surface]));

export const isAbout = (
  { say }: Words,
  { id, name, description }: Pick<Offer, "id" | "name" | "description">,
  query: string,
) => `${say(name)} ${id} ${say(description)}`.toLowerCase().includes(query.toLowerCase());

export function StoreScreen({ query }: { query: string }) {
  const t = useWords();
  const { store: source, manager } = useHost();
  const store = useValue(source);
  const refresh = useAction();
  const [category, setCategory] = useState<Category | "all">("all");
  const [shown, setShown] = useState<string | null>(null);
  const [installed, setInstalled] = useState<string | null>(null);
  // The plugins from before one came from outside, whose id nobody knows.
  const [known, setKnown] = useState<ReadonlySet<string> | null>(null);
  const [isSideloading, setIsSideloading] = useState(false);

  const filters: { value: Category | "all"; label: string }[] = [
    { value: "all", label: t.all },
    ...CATEGORIES.map((value) => ({ value, label: t.categories[value] })),
  ];
  const isUnread = store?.catalog.state === "unread";
  const ask = useEffectEvent(() => refresh.mutate(manager.refresh));
  // Nothing is asked before a person looks.
  useEffect(() => {
    if (isUnread) ask();
  }, [isUnread]);

  if (!store) return <EmptyState title={t.shop.onlyOwnersAdd} />;
  const offer = store.offers.find(({ id }) => id === shown);
  const asking = store.plugins.find(
    ({ id, pending }) => pending.length > 0 && (id === installed || (known && !known.has(id))),
  );
  function finishAsking() {
    setInstalled(null);
    setKnown(null);
  }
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

  const groups = byCategory<Offer | Plugin>(
    [...store.offers, ...store.plugins.filter((it) => it.tier !== "built-in")].filter(
      (it) => (category === "all" || it.category === category) && isAbout(t, it, query),
    ),
  );
  return (
    <>
      {access}
      <div className="title">
        <Choice label={t.shop.category} onChange={setCategory} options={filters} value={category} />
        <span className="note end">{describeCatalog(t, store.catalog)}</span>
        <IconButton
          disabled={refresh.isPending}
          label={t.shop.refresh}
          onClick={() => refresh.mutate(manager.refresh)}
        >
          <ArrowClockwiseIcon />
        </IconButton>
        <Dialog
          isOpen={isSideloading}
          onOpenChange={setIsSideloading}
          title={t.shop.installFrom}
          trigger={<Button look="quiet">{t.shop.installFrom}</Button>}
        >
          <Sideload
            onInstalled={() => setIsSideloading(false)}
            onStart={() => setKnown(new Set(store.plugins.map(({ id }) => id)))}
          />
        </Dialog>
      </div>
      <ErrorText error={refresh.error} />
      {groups.length === 0 && <EmptyState title={t.shop.noPlugins} />}
      {groups.map((group) => (
        <section aria-label={t.categories[group.category]} key={group.category}>
          <h2>{t.categories[group.category]}</h2>
          <div className="cards">
            {group.listed.map((it) => (
              <article aria-label={it.id} key={it.id}>
                {"sha256" in it ? (
                  <button aria-label={t.say(it.name)} onClick={() => setShown(it.id)} type="button">
                    <PluginArt name={t.say(it.name)} size="card" />
                  </button>
                ) : (
                  <PluginArt name={t.say(it.name)} size="card" />
                )}
                <div className="title">
                  <div className="grow">
                    <strong>{t.say(it.name)}</strong>
                    <p className="note">
                      {t.say(it.description)} · {"sha256" in it ? t.tiers[it.tier] : tierOf(t, it)}
                    </p>
                  </div>
                  {"sha256" in it ? (
                    <InstallButton
                      label={t.install}
                      offer={it}
                      onInstalled={() => setInstalled(it.id)}
                    />
                  ) : (
                    <Button disabled>{t.shop.installed}</Button>
                  )}
                </div>
              </article>
            ))}
          </div>
        </section>
      ))}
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
}) => {
  const t = useWords();
  return (
    <article aria-label={offer.id}>
      <Button look="quiet" onClick={back}>
        <CaretLeftIcon />
        {t.store}
      </Button>
      <PluginArt name={t.say(offer.name)} size="large" />
      <div className="title">
        <div className="grow">
          <h2>{t.say(offer.name)}</h2>
          <p className="note">
            {t.say(offer.description)} · {t.tiers[offer.tier]}
          </p>
        </div>
        <InstallButton label={t.install} look="strong" offer={offer} onInstalled={onInstalled} />
      </div>
      <ul className="box">
        {[
          // A Catalog may not say it.
          ...(offer.surfaces.length > 0 ? [[t.plugin.adds, labelsOf(t, offer.surfaces)]] : []),
          [t.version, offer.version],
          ["ID", offer.id],
          ["SHA-256", offer.sha256],
        ].map(([name, value]) => (
          <li key={name}>
            <span className="grow">{name}</span>
            <span className="note">{value}</span>
          </li>
        ))}
      </ul>
      <p className="note">{t.shop.accessNote}</p>
    </article>
  );
};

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
  const t = useWords();
  const { manager } = useHost();
  const install = useAction();
  const run = () => install.mutate(() => manager.install(offer), { onSuccess: onInstalled });
  return (
    <>
      {offer.tier === "third-party" ? (
        <Confirm
          isBusy={install.isPending}
          label={label}
          note={t.shop.thirdPartyWarning}
          run={run}
        />
      ) : (
        <Button disabled={install.isPending} look={look} onClick={run}>
          {install.isPending ? t.working : label}
        </Button>
      )}
      <ErrorText error={install.error} />
    </>
  );
}

function Sideload({ onStart, onInstalled }: { onStart: () => void; onInstalled: () => void }) {
  const t = useWords();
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
        label={t.shop.fileOrUrl}
        onValueChange={setFrom}
        placeholder={t.shop.fileOrUrlHint}
        value={from}
      />
      <p className="warning">{t.shop.thirdPartyWarning}</p>
      <ErrorText error={install.error} />
      <div className="actions">
        <Button disabled={from.trim() === "" || install.isPending} look="strong" onClick={run}>
          {install.isPending ? t.working : t.install}
        </Button>
      </div>
    </>
  );
}

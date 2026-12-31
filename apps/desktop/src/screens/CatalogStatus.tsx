import { ArrowClockwiseIcon } from "@phosphor-icons/react/dist/csr/ArrowClockwise";
import { describeCatalog, isUnasked, type Store } from "@viiiv/client";
import { useWords } from "@viiiv/i18n";
import { useEffect, useEffectEvent } from "react";

import { useAction } from "../action";
import { useHost } from "../host";
import { IconButton } from "../ui/Button";
import { ErrorText } from "../ui/Notice";

export function useRefresh(store: Store | null) {
  const { manager } = useHost();
  const refresh = useAction();
  const run = () => refresh.mutate(manager.refresh);
  const ask = useEffectEvent(run);
  const isNew = store !== null && isUnasked(store);
  useEffect(() => {
    if (isNew) ask();
  }, [isNew]);
  return { ...refresh, run };
}

export function CatalogStatus({ store }: { store: Store }) {
  const t = useWords();
  const refresh = useRefresh(store);
  return (
    <>
      <span className="note end">{describeCatalog(t, store.catalog)}</span>
      <IconButton disabled={refresh.isPending} label={t.shop.refresh} onClick={refresh.run}>
        <ArrowClockwiseIcon />
      </IconButton>
      <ErrorText error={refresh.error} />
    </>
  );
}

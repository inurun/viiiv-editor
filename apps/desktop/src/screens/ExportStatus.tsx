import { CheckCircleIcon } from "@phosphor-icons/react/dist/csr/CheckCircle";
import { WarningCircleIcon } from "@phosphor-icons/react/dist/csr/WarningCircle";
import type { ExportView } from "@viiiv/client";
import { useWords } from "@viiiv/i18n";

import { useAction } from "../action";
import { ipc } from "../ipc";
import { Button } from "../ui/Button";
import { ErrorText } from "../ui/Notice";

// How far the last export is, or how it ended. Why it failed is with what the plugin shows.
export function ExportStatus({
  shown,
  isOnline,
  isHere,
  retry,
}: {
  shown: ExportView;
  isOnline: boolean;
  // Whether the file is on this PC.
  isHere: boolean;
  retry: (action: string) => void;
}) {
  const t = useWords();
  const { file, state, done, total, percent, atMs, action } = shown;
  const { mutate, error } = useAction();
  const lines = total > 0 && <span className="time note">{t.exportPage.lines(done, total)}</span>;
  return (
    <section aria-label={t.exportPage.last} className="export">
      <span className="inline">
        {state === "done" && <CheckCircleIcon />}
        {state === "failed" && <WarningCircleIcon />}
        <strong className="grow">{file}</strong>
        {atMs !== undefined && (
          <span className="time note">{`${t.day(atMs)} ${t.clock(atMs)}`}</span>
        )}
      </span>
      {state !== "done" && (
        <>
          <progress aria-label={t.export} max={100} value={percent} />
          <span className="inline">
            <span role="status">
              {state === "running" ? t.exportPage.running(percent) : t.exportPage.stopped}
            </span>
            {lines}
          </span>
        </>
      )}
      <span className="inline">
        {state === "failed" && action !== undefined && (
          <Button disabled={!isOnline} onClick={() => retry(action)}>
            {t.retry}
          </Button>
        )}
        {state === "done" && isHere && (
          <Button onClick={() => mutate(ipc.openExportsFolder)}>{t.exportPage.showFolder}</Button>
        )}
      </span>
      <ErrorText error={error} />
    </section>
  );
}

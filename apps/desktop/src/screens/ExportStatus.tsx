import { CheckCircleIcon } from "@phosphor-icons/react/dist/csr/CheckCircle";
import { WarningCircleIcon } from "@phosphor-icons/react/dist/csr/WarningCircle";
import type { ExportView } from "@viiiv/client";

import { useAction } from "../action";
import { formatDay } from "../day";
import { ipc } from "../ipc";
import { Button } from "../ui/Button";
import { ErrorText } from "../ui/Notice";

const TIME = new Intl.DateTimeFormat("en-GB", { hour: "2-digit", minute: "2-digit" });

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
  const { file, state, done, total, percent, atMs, action } = shown;
  const { mutate, error } = useAction();
  const lines = total > 0 && <span className="time note">{`Lines ${done}/${total}`}</span>;
  return (
    <section aria-label="Last export" className="export">
      <span className="inline">
        {state === "done" && <CheckCircleIcon />}
        {state === "failed" && <WarningCircleIcon />}
        <strong className="grow">{file}</strong>
        {atMs !== undefined && (
          <span className="time note">{`${formatDay(atMs)} ${TIME.format(atMs)}`}</span>
        )}
      </span>
      {state !== "done" && (
        <>
          <progress aria-label="Export" max={100} value={percent} />
          <span className="inline">
            <span role="status">{state === "running" ? `Exporting ${percent}%` : "Stopped"}</span>
            {lines}
          </span>
        </>
      )}
      <span className="inline">
        {state === "failed" && action !== undefined && (
          <Button disabled={!isOnline} onClick={() => retry(action)}>
            Retry
          </Button>
        )}
        {state === "done" && isHere && (
          <Button onClick={() => mutate(ipc.openExportsFolder)}>Show folder</Button>
        )}
      </span>
      <ErrorText error={error} />
    </section>
  );
}

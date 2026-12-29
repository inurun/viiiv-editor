import { CaretLeftIcon } from "@phosphor-icons/react/dist/csr/CaretLeft";
import { APP_UPDATE_NOTE, describeApp, useValue, type AppStatus } from "@viiiv/client";
import { useState } from "react";

import { useAction } from "../action";
import { useHost } from "../host";
import type { Project } from "../ipc";
import { Button } from "../ui/Button";
import { Confirm } from "../ui/Dialog";
import { EmptyState, ErrorText } from "../ui/Notice";
import { Tabs } from "../ui/Tabs";
import { AccountSettings } from "./AccountSettings";
import { DeviceSettings, RelaySettings } from "./RemoteSettings";

export type SettingsPage = "account" | "devices" | "relay" | "updates";

export function SettingsScreen({
  shared,
  isElsewhere,
  initial,
  back,
}: {
  shared: readonly Project[] | null;
  isElsewhere: boolean;
  initial?: SettingsPage;
  back: () => void;
}) {
  const host = useHost();
  const store = useValue(host.store);
  const account = useValue(host.account);
  const [page, setPage] = useState<string>(initial ?? "account");
  const top = (
    <>
      <Button look="quiet" onClick={back}>
        <CaretLeftIcon />
        戻る
      </Button>
      <h2>この App</h2>
    </>
  );
  if (isElsewhere && !store && !account) {
    return (
      <div className="settings">
        <div className="title">{top}</div>
        <EmptyState title="この PC の設定は、台本のある PC の所有者が行います" />
      </div>
    );
  }
  return (
    <div className="settings">
      <Tabs
        isVertical
        label="設定"
        onChange={setPage}
        tabs={[
          {
            id: "account",
            label: "アカウント",
            content: <AccountSettings isElsewhere={isElsewhere} />,
          },
          ...(shared
            ? [
                {
                  id: "devices",
                  label: "端末",
                  content: <DeviceSettings openRelay={() => setPage("relay")} projects={shared} />,
                },
                { id: "relay", label: "Relay", content: <RelaySettings /> },
              ]
            : []),
          { id: "updates", label: "更新", content: store && <AppSection app={store.app} /> },
        ]}
        top={top}
        value={page}
      />
    </div>
  );
}

export function AppSection({ app }: { app: AppStatus }) {
  const { manager } = useHost();
  const action = useAction();
  return (
    <section aria-label="viiiv 本体">
      <h2>viiiv {app.version}</h2>
      <p>{describeApp(app)}</p>
      {app.state === "available" && app.release.notes !== "" && <pre>{app.release.notes}</pre>}
      <div className="inline">
        <Button disabled={action.isPending} onClick={() => action.mutate(manager.refresh)}>
          更新を確認
        </Button>
        {app.state === "available" && (
          <Confirm
            isBusy={action.isPending}
            label={`${app.release.version} に更新`}
            note={APP_UPDATE_NOTE}
            run={() => action.mutate(() => manager.updateApp(app.release.version))}
          />
        )}
      </div>
      <ErrorText error={action.error} />
    </section>
  );
}

import { useValue } from "@viiiv/client";
import { useEffect, useState } from "react";

import { AccountSettings } from "./AccountSettings";
import { Desk } from "./Desk";
import { projects } from "./host";
import { ipc } from "./ipc";
import { JoinSettings } from "./JoinSettings";
import { NewName, ScriptPicker } from "./pickers";
import { ProjectSettings } from "./ProjectSettings";
import { RemoteSettings } from "./RemoteSettings";
import { createSession, type Session } from "./session";
import { StoreView } from "./StoreView";

// The window of one Project of this PC.
export function ProjectView({ id }: { id: string }) {
  const all = useValue(projects);
  const project = all?.find((found) => found.id === id);
  const { session, error, open } = useSession(id, project?.scripts);

  async function createScript(name: string) {
    await ipc.createScript(name);
    await projects.refresh();
    open(name);
  }

  return (
    <>
      <header>
        <label>
          Project
          <select onChange={({ target }) => void ipc.openProject(target.value)} value={id}>
            {all?.map((found) => (
              <option key={found.id} value={found.id}>
                {found.name}
              </option>
            ))}
          </select>
        </label>
        <ScriptPicker
          open={open}
          opened={session?.at.scriptId ?? null}
          scripts={project?.scripts ?? []}
        />
        <NewName create={createScript} label="新しい Script" />
      </header>
      {error && <p role="alert">{error}</p>}
      <Desk isOnline session={session} workspace={session}>
        <AccountSettings />
        <ProjectSettings projects={all ?? []} />
        <RemoteSettings projects={all ?? []} />
        <JoinSettings />
        <StoreView />
      </Desk>
    </>
  );
}

function useSession(projectId: string, scripts: readonly string[] | undefined) {
  const [chosen, setChosen] = useState<string | null>(null);
  const [session, setSession] = useState<Session | null>(null);
  const [error, setError] = useState("");
  const wanted = chosen ?? (scripts?.includes("default") ? "default" : scripts?.[0]) ?? null;

  useEffect(() => {
    if (wanted === null) return undefined;
    let isWanted = true;
    const next = createSession({ projectId, scriptId: wanted });
    next.open().then(
      () => {
        if (!isWanted) return;
        setError("");
        setSession(next);
      },
      (reason) => {
        if (isWanted) setError(String(reason));
      },
    );
    return () => {
      isWanted = false;
    };
  }, [projectId, wanted]);

  return { session, error, open: setChosen };
}

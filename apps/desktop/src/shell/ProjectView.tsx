import { useValue } from "@viiiv/client";
import { useEffect, useState } from "react";

import { projects } from "../host";
import { ipc } from "../ipc";
import { ProjectsScreen } from "../screens/ProjectsScreen";
import { createSession, type Session } from "../session";
import { Banner, ErrorText } from "../ui/Notice";
import { Shell } from "./Shell";

// The window of one Project of this PC.
export function ProjectView({ id }: { id: string }) {
  const all = useValue(projects);
  const project = all?.find((found) => found.id === id);
  const { session, error, open } = useSession(id, project?.scripts);

  return (
    <Shell
      model={{
        project,
        workspace: session,
        session,
        isOnline: true,
        elsewhere: null,
        open,
        async create(name) {
          await ipc.createScript(name);
          await projects.refresh();
          open(name);
        },
        describeScripts: ipc.scriptViews,
        banner: error && (
          <Banner>
            <ErrorText error={error} />
          </Banner>
        ),
        projects: <ProjectsScreen shown={id} />,
        shared: all ?? [],
      }}
    />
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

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
  const { session, error, open, close } = useSession(id, project?.scripts);

  return (
    <Shell
      model={{
        project,
        workspace: session,
        ...(session && { flush: session.flush }),
        isOnline: true,
        elsewhere: null,
        open,
        async create(name) {
          await ipc.createScript(name);
          await projects.refresh();
          open(name);
        },
        manageScripts: {
          rename: (script, to) => close(script, () => ipc.renameScript(script, to), to),
          remove: (script) => close(script, () => ipc.deleteScript(script), null),
        },
        assets: ipc,
        describeScripts: ipc.scriptViews,
        banner: error !== null && (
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
  const [error, setError] = useState<unknown>(null);
  const [isAway, setIsAway] = useState(false);
  const first = (scripts?.includes("default") ? "default" : scripts?.[0]) ?? null;
  const wanted = isAway ? null : (chosen ?? first);

  useEffect(() => {
    if (wanted === null) return undefined;
    let isWanted = true;
    const next = createSession({ projectId, scriptId: wanted });
    next.open().then(
      () => {
        if (!isWanted) return;
        setError(null);
        setSession(next);
      },
      (reason) => {
        if (isWanted) setError(reason);
      },
    );
    return () => {
      isWanted = false;
    };
  }, [projectId, wanted]);

  // Lets go of the Script while `change` takes its name away, and shows `next` or the first one after it.
  async function close(script: string, change: () => Promise<void>, next: string | null) {
    const isShown = script === wanted;
    if (isShown) {
      setIsAway(true);
      setSession(null);
    }
    try {
      await change();
      if (isShown) setChosen(next);
      await projects.refresh();
    } finally {
      if (isShown) setIsAway(false);
    }
  }

  return { session, error, open: setChosen, close };
}

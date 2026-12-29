import { CSPProvider } from "@base-ui/react/csp-provider";
import { Tooltip } from "@base-ui/react/tooltip";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { useEffect, useState } from "react";

import { ipc, type Subject } from "./ipc";
import { JoinedView } from "./shell/JoinedView";
import { ProjectView } from "./shell/ProjectView";
import { ErrorText } from "./ui/Notice";
import { Toaster } from "./ui/Toaster";

// The Host is on this PC and tells about every change, so nothing goes stale or offline.
const queries = new QueryClient({
  defaultOptions: {
    queries: { networkMode: "always", retry: false, staleTime: Infinity },
    mutations: { networkMode: "always" },
  },
});

export function App() {
  const [subject, setSubject] = useState<Subject | null>(null);
  const [error, setError] = useState("");

  useEffect(() => {
    ipc.subject().then(setSubject, (reason) => setError(String(reason)));
  }, []);

  return (
    <QueryClientProvider client={queries}>
      {/* The CSP of the app allows no inline style element. */}
      <CSPProvider disableStyleElements>
        <Tooltip.Provider>
          <ErrorText error={error} />
          {subject?.type === "project" && <ProjectView id={subject.id} />}
          {subject?.type === "joined" && <JoinedView host={subject.host} />}
          <Toaster />
        </Tooltip.Provider>
      </CSPProvider>
    </QueryClientProvider>
  );
}

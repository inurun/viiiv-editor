import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { useEffect, useState } from "react";

import { ipc, type Subject } from "./ipc";
import { JoinedView } from "./JoinedView";
import { ProjectView } from "./ProjectView";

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
      <main>
        {error && <p role="alert">{error}</p>}
        {subject?.type === "project" && <ProjectView id={subject.id} />}
        {subject?.type === "joined" && <JoinedView host={subject.host} />}
      </main>
    </QueryClientProvider>
  );
}

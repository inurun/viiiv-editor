import { useMutation } from "@tanstack/react-query";
import { useState } from "react";

import { ipc, type Project } from "./ipc";
import { NewName } from "./pickers";

export function ProjectSettings({ projects }: { projects: readonly Project[] }) {
  const [path, setPath] = useState("");
  const change = useMutation({ mutationFn: (run: () => Promise<void>) => run() });
  const registered = projects.filter((project) => project.path !== null);

  return (
    <details>
      <summary>Project の追加</summary>
      <NewName
        create={async (name) => ipc.openProject(await ipc.createProject(name))}
        label="新しい Project"
      />
      <form
        onSubmit={(event) => {
          event.preventDefault();
          change.mutate(async () => {
            await ipc.openProject(await ipc.registerProject(path.trim()));
            setPath("");
          });
        }}
      >
        <input
          aria-label="Project のフォルダ"
          onChange={(event) => setPath(event.target.value)}
          placeholder="この PC のフォルダ（フルパス）"
          required
          value={path}
        />
        <button disabled={change.isPending} type="submit">
          登録
        </button>
      </form>
      {change.error && <p role="alert">{String(change.error)}</p>}
      {registered.length > 0 && (
        <ul aria-label="登録したフォルダ">
          {registered.map(({ id, name, path: folder }) => (
            <li key={id} title={folder ?? undefined}>
              {name}
              <button
                onClick={() => change.mutate(() => ipc.unregisterProject(id))}
                title="一覧から外します。ファイルは残ります。"
                type="button"
              >
                登録を外す
              </button>
            </li>
          ))}
        </ul>
      )}
    </details>
  );
}

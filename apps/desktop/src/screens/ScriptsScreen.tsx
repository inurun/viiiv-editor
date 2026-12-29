import { FileIcon } from "@phosphor-icons/react/dist/csr/File";
import { FilesIcon } from "@phosphor-icons/react/dist/csr/Files";

import { useStarts, type Start } from "../shell/NewScript";
import { Button } from "../ui/Button";
import { EmptyState } from "../ui/Notice";

const ICONS = { empty: FileIcon, template: FilesIcon };

export function ScriptsScreen({
  scripts,
  query,
  open,
  create,
}: {
  scripts: readonly string[];
  query: string;
  open: (script: string) => void;
  create: ((start: Start) => void) | undefined;
}) {
  const starts = useStarts();
  const found = scripts.filter((script) => script.toLowerCase().includes(query.toLowerCase()));
  return (
    <>
      {create && query === "" && (
        <section aria-label="新しい Script">
          <h2>新しい Script</h2>
          <div className="starts">
            {starts.map(({ start, label }) => {
              const StartIcon = ICONS[start];
              return (
                <Button key={start} onClick={() => create(start)}>
                  <StartIcon />
                  {label}
                </Button>
              );
            })}
          </div>
        </section>
      )}
      {found.length === 0 ? (
        <EmptyState
          title={scripts.length === 0 ? "Script はまだありません" : "見つかりませんでした"}
        />
      ) : (
        <ul aria-label="Script の一覧" className="box">
          {found.map((script) => (
            <li key={script}>
              <Button className="grow" look="quiet" onClick={() => open(script)}>
                {script}
              </Button>
            </li>
          ))}
        </ul>
      )}
    </>
  );
}

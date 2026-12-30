import { useQuery } from "@tanstack/react-query";
import { FilmStripIcon } from "@phosphor-icons/react/dist/csr/FilmStrip";
import { FolderOpenIcon } from "@phosphor-icons/react/dist/csr/FolderOpen";
import { ImageIcon } from "@phosphor-icons/react/dist/csr/Image";
import { PlayIcon } from "@phosphor-icons/react/dist/csr/Play";
import { everywhere, useWords } from "@viiiv/i18n";
import { useEffect, useEffectEvent, useState } from "react";

import { useAction } from "../action";
import type { Asset, Media } from "../ipc";
import { play } from "../player";
import type { Model } from "../shell/model";
import { Button, IconButton } from "../ui/Button";
import { Dialog } from "../ui/Dialog";
import { EmptyState, ErrorText } from "../ui/Notice";
import { Choice } from "../ui/ToggleGroup";

const ICONS = { audio: PlayIcon, image: ImageIcon, video: FilmStripIcon };

const UNITS = ["KB", "MB", "GB"];

function formatSize(bytes: number) {
  let size = bytes / 1_000;
  let unit = 0;
  for (; size >= 999.5 && unit < UNITS.length - 1; unit++) size /= 1_000;
  return `${size < 9.95 ? size.toFixed(1) : Math.round(size)} ${UNITS[unit]}`;
}

function splitPath(path: string) {
  const at = path.lastIndexOf("/") + 1;
  return { folder: path.slice(0, at), name: path.slice(at) };
}

type Files = NonNullable<Model["assets"]>;

export function AssetsScreen({
  project,
  query,
  assets,
}: {
  project: string;
  query: string;
  assets: Files | undefined;
}) {
  const t = useWords();
  if (assets) return <AssetList assets={assets} project={project} query={query} />;
  return (
    <EmptyState title={t.files.elsewhere}>
      <p className="note">{t.files.elsewhereNote}</p>
    </EmptyState>
  );
}

function AssetList({ project, query, assets }: { project: string; query: string; assets: Files }) {
  const t = useWords();
  const [media, setMedia] = useState<Media | "all">("all");
  const [shown, setShown] = useState<Asset | null>(null);
  const action = useAction();
  const { data, error } = useQuery({
    queryKey: ["assets", project],
    queryFn: assets.assets,
    // Nothing tells of a file that a person has added in the folder meanwhile.
    staleTime: 0,
    refetchOnWindowFocus: "always",
  });
  const filters: { value: Media | "all"; label: string }[] = [
    { value: "all", label: t.all },
    { value: "audio", label: t.files.audio },
    { value: "image", label: t.files.images },
    { value: "video", label: t.files.video },
  ];
  const wanted = query.trim().toLowerCase();
  const found = data?.files.filter(
    (it) => (media === "all" || it.media === media) && it.path.toLowerCase().includes(wanted),
  );
  const read = async (path: string) => new Uint8Array(await assets.asset(path));

  return (
    <>
      <div className="title">
        <Choice label={t.files.kind} onChange={setMedia} options={filters} value={media} />
        <Button className="end" onClick={() => action.mutate(assets.openProjectFolder)}>
          <FolderOpenIcon />
          {t.files.openFolder}
        </Button>
      </div>
      <ErrorText error={error ?? action.error} />
      {data?.files.length === 0 && (
        <EmptyState title={t.files.none}>
          <p className="note">{t.files.noneNote}</p>
        </EmptyState>
      )}
      {data && data.files.length > 0 && found?.length === 0 && (
        <EmptyState title={t.nothingFound} />
      )}
      {found && found.length > 0 && (
        <ul aria-label={t.assets} className="box assets">
          {found.map((asset) => {
            const { folder, name } = splitPath(asset.path);
            const Icon = ICONS[asset.media];
            return (
              <li key={asset.path}>
                <IconButton
                  label={asset.media === "audio" ? t.files.play(name) : t.files.show(name)}
                  onClick={() =>
                    asset.media === "audio"
                      ? action.mutate(() => play(() => read(asset.path), asset.path))
                      : setShown(asset)
                  }
                >
                  <Icon />
                </IconButton>
                <span className="grow" title={asset.path}>
                  <strong>{name}</strong> <span className="note">{folder}</span>
                </span>
                <span className="note">{formatSize(asset.bytes)}</span>
                <span className="note day">
                  {asset.editedMs === null ? "–" : t.day(asset.editedMs)}
                </span>
              </li>
            );
          })}
        </ul>
      )}
      {data?.isCut && <p className="note">{t.files.cut}</p>}
      <Dialog
        isOpen={shown !== null}
        onOpenChange={(isOpen) => !isOpen && setShown(null)}
        title={shown ? splitPath(shown.path).name : ""}
      >
        {shown && <Preview asset={shown} read={read} />}
      </Dialog>
    </>
  );
}

function Preview({
  asset: { path, media },
  read,
}: {
  asset: Asset;
  read: (path: string) => Promise<Uint8Array<ArrayBuffer>>;
}) {
  const t = useWords();
  const [url, setUrl] = useState<string | null>(null);
  const [error, setError] = useState<unknown>(null);
  const show = useEffectEvent(() => read(path));
  useEffect(() => {
    let made: string | null = null;
    let isWanted = true;
    show().then((bytes) => {
      if (!isWanted) return;
      // An SVG is shown only if its type is known.
      const type = path.toLowerCase().endsWith(".svg") ? "image/svg+xml" : "";
      made = URL.createObjectURL(new Blob([bytes], { type }));
      setUrl(made);
    }, setError);
    return () => {
      isWanted = false;
      if (made !== null) URL.revokeObjectURL(made);
    };
  }, [path]);
  if (error !== null) return <ErrorText error={error} />;
  if (url === null) return <p className="note">{t.loading}</p>;
  const failed = () => setError(everywhere((words) => words.files.unreadable));
  return media === "image" ? (
    <img alt={path} className="media" onError={failed} src={url} />
  ) : (
    // The file is of the person, so nobody else knows what is said in it.
    // oxlint-disable-next-line jsx-a11y/media-has-caption
    <video className="media" controls onError={failed} src={url} />
  );
}

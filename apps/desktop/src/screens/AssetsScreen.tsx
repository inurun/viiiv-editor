import { useQuery } from "@tanstack/react-query";
import { FilmStripIcon } from "@phosphor-icons/react/dist/csr/FilmStrip";
import { FolderOpenIcon } from "@phosphor-icons/react/dist/csr/FolderOpen";
import { ImageIcon } from "@phosphor-icons/react/dist/csr/Image";
import { PlayIcon } from "@phosphor-icons/react/dist/csr/Play";
import { useEffect, useEffectEvent, useState } from "react";

import { useAction } from "../action";
import { formatDay } from "../day";
import type { Asset, Media } from "../ipc";
import { play } from "../player";
import type { Model } from "../shell/model";
import { Button, IconButton } from "../ui/Button";
import { Dialog } from "../ui/Dialog";
import { EmptyState, ErrorText } from "../ui/Notice";
import { Choice } from "../ui/ToggleGroup";

const FILTERS: { value: Media | "all"; label: string }[] = [
  { value: "all", label: "All" },
  { value: "audio", label: "Audio" },
  { value: "image", label: "Images" },
  { value: "video", label: "Video" },
];

const ACTIONS = {
  audio: { label: "Play", Icon: PlayIcon },
  image: { label: "Show", Icon: ImageIcon },
  video: { label: "Show", Icon: FilmStripIcon },
};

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
  if (assets) return <AssetList assets={assets} project={project} query={query} />;
  return (
    <EmptyState title="Assets stay on the other PC">
      <p className="note">Open this Project there to see its files.</p>
    </EmptyState>
  );
}

function AssetList({ project, query, assets }: { project: string; query: string; assets: Files }) {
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
  const wanted = query.trim().toLowerCase();
  const found = data?.files.filter(
    (it) => (media === "all" || it.media === media) && it.path.toLowerCase().includes(wanted),
  );
  const read = async (path: string) => new Uint8Array(await assets.asset(path));

  return (
    <>
      <div className="title">
        <Choice label="Kind of file" onChange={setMedia} options={FILTERS} value={media} />
        <Button className="end" onClick={() => action.mutate(assets.openProjectFolder)}>
          <FolderOpenIcon />
          Open folder
        </Button>
      </div>
      <ErrorText error={error ?? action.error} />
      {data?.files.length === 0 && (
        <EmptyState title="No assets yet">
          <p className="note">
            Put audio, images and video into the folder of this Project to see them here.
          </p>
        </EmptyState>
      )}
      {data && data.files.length > 0 && found?.length === 0 && <EmptyState title="Nothing found" />}
      {found && found.length > 0 && (
        <ul aria-label="Assets" className="box assets">
          {found.map((asset) => {
            const { folder, name } = splitPath(asset.path);
            const { label, Icon } = ACTIONS[asset.media];
            return (
              <li key={asset.path}>
                <IconButton
                  label={`${label} ${name}`}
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
                  {asset.editedMs === null ? "–" : formatDay(asset.editedMs)}
                </span>
              </li>
            );
          })}
        </ul>
      )}
      {data?.isCut && (
        <p className="note">This folder has too many files. Some of them are not shown.</p>
      )}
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
  const [url, setUrl] = useState<string | null>(null);
  const [error, setError] = useState("");
  const show = useEffectEvent(() => read(path));
  useEffect(() => {
    let made: string | null = null;
    let isWanted = true;
    show().then(
      (bytes) => {
        if (!isWanted) return;
        // An SVG is shown only if its type is known.
        const type = path.toLowerCase().endsWith(".svg") ? "image/svg+xml" : "";
        made = URL.createObjectURL(new Blob([bytes], { type }));
        setUrl(made);
      },
      (reason) => setError(String(reason)),
    );
    return () => {
      isWanted = false;
      if (made !== null) URL.revokeObjectURL(made);
    };
  }, [path]);
  if (error !== "") return <ErrorText error={error} />;
  if (url === null) return <p className="note">Loading…</p>;
  const failed = () => setError("This file can’t be shown here");
  return media === "image" ? (
    <img alt={path} className="media" onError={failed} src={url} />
  ) : (
    // The file is of the person, so nobody else knows what is said in it.
    // oxlint-disable-next-line jsx-a11y/media-has-caption
    <video className="media" controls onError={failed} src={url} />
  );
}

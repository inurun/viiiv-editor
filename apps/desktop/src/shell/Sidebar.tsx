import { SlidersHorizontalIcon } from "@phosphor-icons/react/dist/csr/SlidersHorizontal";
import { useValue } from "@viiiv/client";

import { useHost } from "../host";
import { Button, IconButton } from "../ui/Button";
import { ResizeHandle } from "../ui/ResizeHandle";
import { isPlace, type Model, type Place, type Screen } from "./model";
import { NewScriptMenu, type Start } from "./NewScript";

const PLACES: { place: Place; label: string; isManaged?: boolean }[] = [
  { place: "scripts", label: "Scripts" },
  { place: "assets", label: "Assets" },
  { place: "plugins", label: "Plugins", isManaged: true },
  { place: "store", label: "Store", isManaged: true },
];

type Props = {
  model: Model;
  screen: Screen;
  go: (screen: Screen) => void;
  open: (script: string) => void;
  openScriptSettings: () => void;
  openSettings: () => void;
  create: ((start: Start) => void) | undefined;
};

export const Sidebar = (props: Props) => (
  <nav aria-label={isPlace(props.screen) ? "Project" : "Scripts"} className="sidebar">
    <ResizeHandle edge="right" label="Sidebar width" max={400} min={140} name="--sidebar" />
    {isPlace(props.screen) ? <Places {...props} /> : <Scripts {...props} />}
    <Button className="last" look="quiet" onClick={props.openSettings}>
      Settings
    </Button>
  </nav>
);

function Places({ model: { project, elsewhere }, screen, go }: Props) {
  const store = useValue(useHost().store);
  // A guest manages nothing.
  const places = PLACES.filter(({ isManaged }) => !isManaged || elsewhere === null || store);
  const waiting =
    store?.plugins.filter((it) => (it.isEnabled && it.pending.length > 0) || it.update).length ?? 0;
  return (
    <>
      <h2>{project?.name || "Project"}</h2>
      {places.map(({ place, label }) => (
        <Button
          aria-current={place === screen ? "page" : undefined}
          key={place}
          look="quiet"
          onClick={() => go(place)}
        >
          {label}
          {place === "plugins" && waiting > 0 && (
            <span className="count" title="Plugins that need access or have an update">
              {waiting}
            </span>
          )}
        </Button>
      ))}
    </>
  );
}

function Scripts({ model: { project, workspace }, open, openScriptSettings, create }: Props) {
  return (
    <>
      <div className="heading">
        <h2>Scripts</h2>
        {create && <NewScriptMenu create={create} workspace={workspace} />}
      </div>
      <ul className="scripts">
        {project?.scripts.map((script) => {
          const isOpen = script === workspace?.at.scriptId;
          return (
            <li className={isOpen ? "current" : undefined} key={script}>
              <Button
                aria-current={isOpen ? "page" : undefined}
                look="quiet"
                onClick={() => open(script)}
              >
                <span>{script}</span>
              </Button>
              {isOpen && (
                <IconButton label="Script settings" onClick={openScriptSettings}>
                  <SlidersHorizontalIcon />
                </IconButton>
              )}
            </li>
          );
        })}
      </ul>
    </>
  );
}

import { SlidersHorizontalIcon } from "@phosphor-icons/react/dist/csr/SlidersHorizontal";
import { useValue } from "@viiiv/client";
import { useWords, type Words } from "@viiiv/i18n";

import { useHost } from "../host";
import { Button, IconButton } from "../ui/Button";
import { ResizeHandle } from "../ui/ResizeHandle";
import { isPlace, type Model, type Place, type Screen } from "./model";
import { NewScriptMenu, type Start } from "./NewScript";

const PLACES: { place: Place; label: (t: Words) => string; isManaged?: boolean }[] = [
  { place: "scripts", label: (t) => t.scriptList },
  { place: "assets", label: (t) => t.assets },
  { place: "plugins", label: (t) => t.plugins, isManaged: true },
  { place: "store", label: (t) => t.store, isManaged: true },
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

export const Sidebar = (props: Props) => {
  const t = useWords();
  return (
    <nav aria-label={isPlace(props.screen) ? t.project : t.scriptList} className="sidebar">
      <ResizeHandle
        edge="right"
        label={t.header.sidebarWidth}
        max={400}
        min={140}
        name="--sidebar"
      />
      {isPlace(props.screen) ? <Places {...props} /> : <Scripts {...props} />}
      <Button className="last" look="quiet" onClick={props.openSettings}>
        {t.settings}
      </Button>
    </nav>
  );
};

function Places({ model: { project, elsewhere }, screen, go }: Props) {
  const t = useWords();
  const store = useValue(useHost().store);
  // A guest manages nothing.
  const places = PLACES.filter(({ isManaged }) => !isManaged || elsewhere === null || store);
  const waiting =
    store?.plugins.filter((it) => (it.isEnabled && it.pending.length > 0) || it.update).length ?? 0;
  return (
    <>
      <h2>{(project && t.say(project.name)) || t.project}</h2>
      {places.map(({ place, label }) => (
        <Button
          aria-current={place === screen ? "page" : undefined}
          key={place}
          look="quiet"
          onClick={() => go(place)}
        >
          {label(t)}
          {place === "plugins" && waiting > 0 && (
            <span className="count" title={t.plugin.waitingNote}>
              {waiting}
            </span>
          )}
        </Button>
      ))}
    </>
  );
}

function Scripts({ model: { project, workspace }, open, openScriptSettings, create }: Props) {
  const t = useWords();
  return (
    <>
      <div className="heading">
        <h2>{t.scriptList}</h2>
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
                <IconButton label={t.scriptPage.settings} onClick={openScriptSettings}>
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

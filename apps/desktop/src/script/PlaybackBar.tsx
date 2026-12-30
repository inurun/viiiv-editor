import { ArrowsClockwiseIcon } from "@phosphor-icons/react/dist/csr/ArrowsClockwise";
import { CircleNotchIcon } from "@phosphor-icons/react/dist/csr/CircleNotch";
import { PauseIcon } from "@phosphor-icons/react/dist/csr/Pause";
import { PlayIcon } from "@phosphor-icons/react/dist/csr/Play";
import { StopIcon } from "@phosphor-icons/react/dist/csr/Stop";
import { formatClock, plural, useValue } from "@viiiv/client";
import { useEffect } from "react";

import { useKeysOf } from "../commands/dispatcher";
import type { Voices } from "../ipc";
import type { Session } from "../session";
import { Button, CloseButton, IconButton } from "../ui/Button";
import type { Jump } from "./find";

// Plays the Script and makes what cannot be heard yet.
export function PlaybackBar({
  session,
  isOnline,
  jump,
}: {
  session: Session;
  isOnline: boolean;
  jump: Jump;
}) {
  const { playback, watchVoices } = session;
  const voices = useValue(session.voices);
  const isPlaying = useValue(playback.isPlaying);
  const [play, stop] = [useKeysOf("editor.play"), useKeysOf("editor.stop")];
  useEffect(watchVoices, [watchVoices]);
  return (
    <div aria-label="Playback" className="playback" role="group">
      {voices && <Making isOnline={isOnline} jump={jump} session={session} voices={voices} />}
      <span className="time note">
        <Position session={session} /> / {formatClock(voices?.lengthMs ?? 0)}
      </span>
      <IconButton
        disabled={!isOnline && !isPlaying}
        keys={play}
        label={isPlaying ? "Pause" : "Play"}
        onClick={isPlaying ? playback.pause : playback.play}
      >
        {isPlaying ? <PauseIcon weight="fill" /> : <PlayIcon weight="fill" />}
      </IconButton>
      <IconButton keys={stop} label="Stop" onClick={playback.stop}>
        <StopIcon weight="fill" />
      </IconButton>
    </div>
  );
}

// It changes many times a second, so nothing else does with it.
const Position = ({ session }: { session: Session }) =>
  formatClock(useValue(session.playback.position));

function Making({
  voices: { missing, making, failed },
  session,
  isOnline,
  jump,
}: {
  voices: Voices;
  session: Session;
  isOnline: boolean;
  jump: Jump;
}) {
  const update = useKeysOf("editor.updateVoices");
  // Those that failed are tried again together with the others.
  const isRetry = failed !== null && failed.count === missing;
  return (
    <>
      {making && (
        <span className="making note" role="status">
          <CircleNotchIcon className="spinner" />
          <span aria-label={`${making.done} of ${plural(making.total, "voice")} made`}>
            {making.done}/{making.total}
          </span>
          <CloseButton
            disabled={!isOnline}
            label="Stop making voices"
            onClick={session.stopVoices}
          />
        </span>
      )}
      {failed && (
        <Button
          className="failed"
          look="quiet"
          onClick={() => jump({ index: failed.index, id: failed.row })}
          title={failed.reason}
        >
          {plural(failed.count, "voice")} failed
        </Button>
      )}
      {missing > 0 && (
        <Button
          disabled={!isOnline}
          onClick={() => void session.updateVoices()}
          title={update && `Update voices ${update}`}
        >
          <ArrowsClockwiseIcon />
          {isRetry ? "Retry" : `Update ${plural(missing, "voice")}`}
        </Button>
      )}
    </>
  );
}

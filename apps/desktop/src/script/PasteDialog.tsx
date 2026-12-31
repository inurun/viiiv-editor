import {
  knownSpeaker,
  NEW_SPEAKER,
  NOT_SPEAKER,
  usePaste,
  type Cast,
  type Entry,
  type Pasted,
  type PasteChoice,
  type Workspace,
} from "@viiiv/client";
import { useWords } from "@viiiv/i18n";

import { useAction } from "../action";
import { Button } from "../ui/Button";
import { Dialog } from "../ui/Dialog";
import { Initial } from "../ui/Initial";
import { ErrorText } from "../ui/Notice";
import { Select } from "../ui/Select";

const MAX_SHOWN = 50;

type Props = {
  workspace: Workspace;
  close: () => void;
  // Takes those that were added out of `pasted`, and throws why others were not.
  put: (entries: readonly Entry[], cast: Cast | null) => Promise<void>;
};

// What was pasted stays here if it is refused, since nothing else has it.
export const PasteDialog = ({ pasted, ...props }: Props & { pasted: readonly Pasted[] | null }) => {
  const t = useWords();
  return (
    <Dialog
      isOpen={pasted !== null}
      onOpenChange={(isOpen) => !isOpen && props.close()}
      shape="medium"
      title={t.paste.title}
    >
      {pasted && <Review {...props} pasted={pasted} />}
    </Dialog>
  );
};

function Review({ pasted, workspace, close, put }: Props & { pasted: readonly Pasted[] }) {
  const t = useWords();
  const { mutate, error, isPending } = useAction();
  const { speakers, choices, choose, entries, add } = usePaste({
    pasted,
    workspace,
    uuid: () => crypto.randomUUID(),
    put,
  });

  return (
    <>
      {choices.length > 0 && (
        <ul aria-label={t.speakers} className="names">
          {choices.map(([name, choice]) => (
            <li key={name}>
              <span className="grow">{name}</span>
              <Select
                label={t.paste.speakerFor(name)}
                onChange={(value) => choose(name, value as PasteChoice)}
                options={[
                  ...speakers.map(({ value, label }) => ({ value: knownSpeaker(value), label })),
                  { value: NEW_SPEAKER, label: t.paste.newSpeaker },
                  { value: NOT_SPEAKER, label: t.paste.notSpeaker },
                ]}
                value={choice}
              />
            </li>
          ))}
        </ul>
      )}
      <ol className="preview">
        {entries.slice(0, MAX_SHOWN).map(({ kind, text, speaker }, at) => (
          // Nothing in the list has a state of its own.
          // oxlint-disable-next-line react/no-array-index-key
          <li className={kind} key={at}>
            {speaker !== undefined && <Initial name={speaker} />}
            <span>{text}</span>
          </li>
        ))}
      </ol>
      {entries.length > MAX_SHOWN && (
        <p className="note">{t.paste.more(entries.length - MAX_SHOWN)}</p>
      )}
      <ErrorText error={error} />
      <div className="actions">
        <Button onClick={close}>{t.cancel}</Button>
        <Button disabled={isPending} look="strong" onClick={() => mutate(add)}>
          {t.addCount(entries.length)}
        </Button>
      </div>
    </>
  );
}

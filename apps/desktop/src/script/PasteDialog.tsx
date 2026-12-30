import { usePanel, type Workspace } from "@viiiv/client";
import { useState } from "react";

import { useAction } from "../action";
import { Button } from "../ui/Button";
import { Dialog } from "../ui/Dialog";
import { Initial } from "../ui/Initial";
import { ErrorText } from "../ui/Notice";
import { Select } from "../ui/Select";
import {
  entriesOf,
  guess,
  idOf,
  KEEP,
  known,
  NEW,
  type Choice,
  type Entry,
  type Pasted,
} from "./paste";
import { addSpeakers, castIn, newSpeakerId, PICKER, type Cast } from "./speakers";

const MAX_SHOWN = 50;

type Props = {
  workspace: Workspace;
  close: () => void;
  // Throws why lines were not added. Those that were are no longer in `pasted` then.
  put: (entries: readonly Entry[], cast: Cast | null) => Promise<void>;
};

// What was pasted stays here if it is refused, since nothing else has it.
export const PasteDialog = ({ pasted, ...props }: Props & { pasted: readonly Pasted[] | null }) => (
  <Dialog
    isOpen={pasted !== null}
    onOpenChange={(isOpen) => !isOpen && props.close()}
    shape="medium"
    title="Paste"
  >
    {pasted && <Review {...props} pasted={pasted} />}
  </Dialog>
);

function Review({ pasted, workspace, close, put }: Props & { pasted: readonly Pasted[] }) {
  const cast = castIn(usePanel(workspace.panels, PICKER.surface, PICKER.row));
  const [chosen, setChosen] = useState<ReadonlyMap<string, Choice>>(new Map());
  const { mutate, error, isPending } = useAction();

  const guessed = cast ? guess(pasted, cast.speakers) : new Map<string, Choice>();
  const choices = new Map([...guessed].map(([name, it]) => [name, chosen.get(name) ?? it]));
  const entries = entriesOf(pasted, choices);
  const labels = new Map(cast?.speakers.map(({ value, label }) => [value, label]));
  const speakerOf = ({ name }: Pasted) => {
    const choice = name === undefined ? KEEP : (choices.get(name) ?? KEEP);
    if (choice === KEEP) return undefined;
    return choice === NEW ? name : labels.get(idOf(choice)!);
  };

  const add = () =>
    mutate(async () => {
      const added = [...choices].flatMap(([name, choice]) =>
        choice === NEW ? [{ id: newSpeakerId(), name }] : [],
      );
      const final = new Map(choices);
      for (const { name, id } of added) final.set(name, known(id));
      if (cast && added.length > 0) {
        await addSpeakers(workspace, cast.plugin, added);
      }
      // The new speakers are there even if lines are refused, and the guess for fewer lines may be another.
      setChosen(final);
      await put(entriesOf(pasted, final), cast);
      close();
    });

  return (
    <>
      {choices.size > 0 && cast && (
        <ul aria-label="Speakers" className="names">
          {[...choices].map(([name, choice]) => (
            <li key={name}>
              <span className="grow">{name}</span>
              <Select
                label={`Speaker for ${name}`}
                onChange={(value) => setChosen(new Map(chosen).set(name, value as Choice))}
                options={[
                  ...cast.speakers.map(({ value, label }) => ({ value: known(value), label })),
                  { value: NEW, label: "New speaker" },
                  { value: KEEP, label: "Not a speaker" },
                ]}
                value={choice}
              />
            </li>
          ))}
        </ul>
      )}
      <ol className="preview">
        {entries.slice(0, MAX_SHOWN).map(({ kind, text }, at) => {
          const speaker = speakerOf(pasted[at]!);
          return (
            // Nothing in the list has a state of its own.
            // oxlint-disable-next-line react/no-array-index-key
            <li className={kind} key={at}>
              {speaker !== undefined && <Initial name={speaker} />}
              <span>{text}</span>
            </li>
          );
        })}
      </ol>
      {entries.length > MAX_SHOWN && <p className="note">{entries.length - MAX_SHOWN} more</p>}
      <ErrorText error={error} />
      <div className="actions">
        <Button onClick={close}>Cancel</Button>
        <Button disabled={isPending} look="strong" onClick={add}>
          Add {entries.length}
        </Button>
      </div>
    </>
  );
}

import { ArrowDownIcon } from "@phosphor-icons/react/dist/csr/ArrowDown";
import { ArrowUpIcon } from "@phosphor-icons/react/dist/csr/ArrowUp";
import { CaretDownIcon } from "@phosphor-icons/react/dist/csr/CaretDown";
import { CaretRightIcon } from "@phosphor-icons/react/dist/csr/CaretRight";
import { ListIcon } from "@phosphor-icons/react/dist/csr/List";
import { useWords, type Words } from "@viiiv/i18n";
import { useState } from "react";

import type { Match } from "../ipc";
import { isComposing } from "../keys";
import { Button, CloseButton, IconButton } from "../ui/Button";
import { TextField } from "../ui/Field";
import { EmptyState, ErrorText } from "../ui/Notice";
import type { Find, Jump } from "./find";

// The Host tells no more than these.
const MAX_MATCHES = 100;

const countOf = (t: Words, { length }: readonly Match[]) =>
  `${t.count(length)}${length >= MAX_MATCHES ? "+" : ""}`;

const Replacement = ({ find }: { find: Find }) => {
  const t = useWords();
  return (
    <TextField
      isLabelHidden
      label={t.find.replaceWith}
      onValueChange={find.setReplacement}
      placeholder={t.find.replaceWith}
      value={find.replacement}
    />
  );
};

const ReplaceAll = ({ find }: { find: Find }) => {
  const t = useWords();
  return (
    <Button disabled={find.query === "" || find.isPending} onClick={find.replaceAll}>
      {t.find.replaceAll}
    </Button>
  );
};

// Lies over the Script, which moves from one match to the next.
export function FindBar({
  find,
  openPanel,
  close,
}: {
  find: Find;
  openPanel: () => void;
  close: () => void;
}) {
  const t = useWords();
  const [isReplacing, setIsReplacing] = useState(false);
  const { matches, at } = find;
  const current = matches?.[at];
  return (
    <form
      aria-label={t.find.title}
      className="find-bar"
      onKeyDown={(event) => !isComposing(event) && event.key === "Escape" && close()}
      onSubmit={(event) => {
        event.preventDefault();
        find.next();
      }}
      role="search"
    >
      <IconButton
        aria-expanded={isReplacing}
        label={t.find.showReplace}
        onClick={() => setIsReplacing(!isReplacing)}
      >
        {isReplacing ? <CaretDownIcon /> : <CaretRightIcon />}
      </IconButton>
      <div>
        <div className="inline">
          <TextField
            // A person opens the bar to type.
            // oxlint-disable-next-line jsx-a11y/no-autofocus
            autoFocus
            isLabelHidden
            label={t.find.find}
            onValueChange={find.setQuery}
            placeholder={t.find.find}
            value={find.query}
          />
          <span className="count" role="status">
            {matches && (matches.length === 0 ? "0" : `${at + 1}/${countOf(t, matches)}`)}
          </span>
          <IconButton disabled={!current} label={t.find.previous} onClick={() => find.step(-1)}>
            <ArrowUpIcon />
          </IconButton>
          <IconButton label={t.find.next} type="submit">
            <ArrowDownIcon />
          </IconButton>
          <IconButton label={t.find.showAll} onClick={openPanel}>
            <ListIcon />
          </IconButton>
          <CloseButton label={t.find.close} onClick={close} />
        </div>
        {isReplacing && (
          <div className="inline">
            <Replacement find={find} />
            <Button
              disabled={!current || !find.canReplace}
              onClick={() => current && find.replace(current)}
            >
              {t.find.replace}
            </Button>
            <ReplaceAll find={find} />
          </div>
        )}
        <ErrorText error={find.error} />
      </div>
    </form>
  );
}

export function FindPanel({ find, jump }: { find: Find; jump: Jump }) {
  const t = useWords();
  const { matches, query } = find;
  return (
    <>
      <form
        aria-label={t.find.inScript}
        className="inline"
        onSubmit={(event) => {
          event.preventDefault();
          find.find();
        }}
        role="search"
      >
        <TextField
          isLabelHidden
          label={t.find.find}
          onValueChange={find.setQuery}
          placeholder={t.find.find}
          required
          value={query}
        />
        <Replacement find={find} />
        <Button type="submit">{t.find.find}</Button>
        <ReplaceAll find={find} />
        {matches && <span className="note end">{t.find.results(countOf(t, matches))}</span>}
      </form>
      <ErrorText error={find.error} />
      {matches?.length === 0 && <EmptyState title={t.nothingFound} />}
      <ul className="matches">
        {matches?.map((match) => (
          <li key={match.id}>
            <MatchButton jump={jump} match={match} query={find.found} />
            <Button disabled={!find.canReplace} onClick={() => find.replace(match)}>
              {t.find.replace}
            </Button>
          </li>
        ))}
      </ul>
    </>
  );
}

export function MatchButton({
  match,
  jump,
  query = "",
}: {
  match: Match;
  jump: Jump;
  query?: string;
}) {
  const t = useWords();
  const { index, text } = match;
  const at = query === "" ? -1 : text.indexOf(query);
  return (
    <Button look="quiet" onClick={() => jump(match)}>
      <span className="time note">{index + 1}</span>
      {at < 0 ? (
        <span>{text || t.empty}</span>
      ) : (
        <span>
          {text.slice(0, at)}
          <mark>{query}</mark>
          {text.slice(at + query.length)}
        </span>
      )}
    </Button>
  );
}

import { ArrowDownIcon } from "@phosphor-icons/react/dist/csr/ArrowDown";
import { ArrowUpIcon } from "@phosphor-icons/react/dist/csr/ArrowUp";
import { CaretDownIcon } from "@phosphor-icons/react/dist/csr/CaretDown";
import { CaretRightIcon } from "@phosphor-icons/react/dist/csr/CaretRight";
import { ListIcon } from "@phosphor-icons/react/dist/csr/List";
import { useState } from "react";

import type { Match } from "../ipc";
import { isComposing } from "../keys";
import { Button, CloseButton, IconButton } from "../ui/Button";
import { TextField } from "../ui/Field";
import { EmptyState, ErrorText } from "../ui/Notice";
import type { Find, Jump } from "./find";

// The Host tells no more than these.
const MAX_MATCHES = 100;

const countOf = ({ length }: readonly Match[]) => `${length}${length >= MAX_MATCHES ? "+" : ""}`;

const Replacement = ({ find }: { find: Find }) => (
  <TextField
    isLabelHidden
    label="置き換える文字"
    onValueChange={find.setReplacement}
    placeholder="置き換える文字"
    value={find.replacement}
  />
);

const ReplaceAll = ({ find }: { find: Find }) => (
  <Button disabled={find.query === "" || find.isPending} onClick={find.replaceAll}>
    すべて置換
  </Button>
);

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
  const [isReplacing, setIsReplacing] = useState(false);
  const { matches, at } = find;
  const current = matches?.[at];
  return (
    <form
      aria-label="検索と置換"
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
        label="置換"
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
            label="検索"
            onValueChange={find.setQuery}
            placeholder="検索"
            value={find.query}
          />
          <span className="count" role="status">
            {matches && (matches.length === 0 ? "0" : `${at + 1}/${countOf(matches)}`)}
          </span>
          <IconButton disabled={!current} label="前へ" onClick={() => find.step(-1)}>
            <ArrowUpIcon />
          </IconButton>
          <IconButton label="次へ" type="submit">
            <ArrowDownIcon />
          </IconButton>
          <IconButton label="一覧で見る" onClick={openPanel}>
            <ListIcon />
          </IconButton>
          <CloseButton label="検索を閉じる" onClick={close} />
        </div>
        {isReplacing && (
          <div className="inline">
            <Replacement find={find} />
            <Button
              disabled={!current || !find.canReplace}
              onClick={() => current && find.replace(current)}
            >
              置換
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
  const { matches, query } = find;
  return (
    <>
      <form
        aria-label="台本の検索"
        className="inline"
        onSubmit={(event) => {
          event.preventDefault();
          find.find();
        }}
        role="search"
      >
        <TextField
          isLabelHidden
          label="探す文字"
          onValueChange={find.setQuery}
          placeholder="検索"
          required
          value={query}
        />
        <Replacement find={find} />
        <Button type="submit">検索</Button>
        <ReplaceAll find={find} />
        {matches && <span className="note end">{countOf(matches)} 件</span>}
      </form>
      <ErrorText error={find.error} />
      {matches?.length === 0 && <EmptyState title="見つかりませんでした" />}
      <ul className="matches">
        {matches?.map((match) => (
          <li key={match.id}>
            <MatchButton jump={jump} match={match} query={find.found} />
            <Button disabled={!find.canReplace} onClick={() => find.replace(match)}>
              置換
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
  const { index, text } = match;
  const at = query === "" ? -1 : text.indexOf(query);
  return (
    <Button look="quiet" onClick={() => jump(match)}>
      <span className="time note">{index + 1}</span>
      {at < 0 ? (
        <span>{text || "（空）"}</span>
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

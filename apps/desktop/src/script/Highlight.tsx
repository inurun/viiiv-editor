import { useValue, type Value } from "@viiiv/client";
import { Fragment } from "react";

// Lies behind the field of a row, which cannot mark a part of its own text.
export function Highlight({ text, wanted }: { text: string; wanted: Value<string> }) {
  const query = useValue(wanted);
  if (query === "" || !text.includes(query)) return null;
  return (
    <span aria-hidden className="found">
      {text.split(query).map((part, at) => (
        // The parts have nothing but their place.
        // oxlint-disable-next-line react/no-array-index-key
        <Fragment key={at}>
          {at > 0 && <mark>{query}</mark>}
          {part}
        </Fragment>
      ))}
    </span>
  );
}

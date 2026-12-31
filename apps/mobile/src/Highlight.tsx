import { markNotes, useValue, type Note, type Value } from "@viiiv/client";
import { Fragment } from "react";
import { StyleSheet, Text } from "react-native";

export function Marked({ text, query }: { text: string; query: string }) {
  if (query === "" || !text.includes(query)) return text;
  return text.split(query).map((part, at) => (
    // The parts have nothing but their place.
    // oxlint-disable-next-line react/no-array-index-key
    <Fragment key={at}>
      {at > 0 && <Text style={styles.mark}>{query}</Text>}
      {part}
    </Fragment>
  ));
}

const Noted = ({ text, notes }: { text: string; notes: readonly Note[] }) =>
  markNotes(text, notes).map(({ text: part, kinds }, at) => (
    // The parts have nothing but their place.
    // oxlint-disable-next-line react/no-array-index-key
    <Text key={at} style={kinds[0] && [styles.noted, styles[kinds[0]]]}>
      {part}
    </Text>
  ));

// Apart from the row, which does not render again when a person looks for something else.
export function Highlight({
  text,
  wanted,
  notes,
}: {
  text: string;
  wanted: Value<string>;
  notes: readonly Note[] | undefined;
}) {
  const query = useValue(wanted);
  if (query === "" && notes) return <Noted notes={notes} text={text} />;
  return <Marked query={query} text={text} />;
}

const styles = StyleSheet.create({
  mark: { backgroundColor: "#ffe08a" },
  noted: { textDecorationLine: "underline" },
  issue: { textDecorationColor: "#b85c00" },
  suggestion: { textDecorationColor: "steelblue" },
});

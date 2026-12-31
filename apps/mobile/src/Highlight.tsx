import { useValue, type Value } from "@viiiv/client";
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

// Apart from the row, which does not render again when a person looks for something else.
export const Highlight = ({ text, wanted }: { text: string; wanted: Value<string> }) => (
  <Marked query={useValue(wanted)} text={text} />
);

const styles = StyleSheet.create({ mark: { backgroundColor: "#ffe08a" } });

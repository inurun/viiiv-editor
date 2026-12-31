import { kindOf, partsAround, type ChosenNotes, type Note, type Workspace } from "@viiiv/client";
import { useWords } from "@viiiv/i18n";
import { Button, StyleSheet, Text, View } from "react-native";

type Reviewed = Pick<Workspace, "accept" | "dismiss">;

// Tells in a row how many there are of each kind.
export function NoteBadges({ id, notes }: { id: number; notes: readonly Note[] }) {
  const t = useWords();
  const suggestions = notes.filter((note) => kindOf(note) === "suggestion").length;
  const issues = notes.length - suggestions;
  return (
    <View accessibilityLabel={t.notes.ofRow(id)} style={styles.badges}>
      {issues > 0 && <Text style={[styles.badge, styles.issue]}>!{issues}</Text>}
      {suggestions > 0 && <Text style={[styles.badge, styles.suggestion]}>✎{suggestions}</Text>}
    </View>
  );
}

// What the row would be, or the part that an Issue is about.
export function NoteText({
  text,
  note,
  shorten = (before) => before,
}: {
  text: string;
  note: Note;
  shorten?: (before: string) => string;
}) {
  const { before, part, after } = partsAround(text, note);
  const isRemoval = note.replacement === "";
  return (
    <>
      {shorten(before)}
      <Text style={isRemoval ? styles.removed : styles.part}>
        {isRemoval ? part : (note.replacement ?? part)}
      </Text>
      {after}
    </>
  );
}

export function NoteButtons({
  row,
  note,
  workspace: { accept, dismiss },
  isOnline,
}: {
  row: number;
  note: Note;
  workspace: Reviewed;
  isOnline: boolean;
}) {
  const t = useWords();
  const send = (review: (chosen: ChosenNotes) => Promise<boolean>) => () =>
    void review({ type: "one", row, id: note.id });
  return (
    <>
      {kindOf(note) === "suggestion" && (
        <Button disabled={!isOnline} onPress={send(accept)} title={t.notes.accept} />
      )}
      <Button disabled={!isOnline} onPress={send(dismiss)} title={t.notes.dismiss} />
    </>
  );
}

// All about one line, with what a person can do about each.
export function NoteCards({
  row,
  text,
  notes,
  ...props
}: {
  row: number;
  text: string;
  notes: readonly Note[];
  workspace: Reviewed;
  isOnline: boolean;
}) {
  const t = useWords();
  return notes.map((note) => (
    <View key={note.id} style={styles.card}>
      <View style={styles.about}>
        {note.replacement !== undefined && (
          <Text>
            <NoteText note={note} text={text} />
          </Text>
        )}
        <Text style={note.replacement !== undefined && styles.note}>{t.say(note.message)}</Text>
      </View>
      <NoteButtons note={note} row={row} {...props} />
    </View>
  ));
}

const styles = StyleSheet.create({
  badges: { flexDirection: "row", gap: 4 },
  badge: { paddingHorizontal: 6, fontSize: 12, color: "#fff" },
  issue: { backgroundColor: "#b85c00" },
  suggestion: { backgroundColor: "steelblue" },
  part: { fontWeight: "bold" },
  removed: { textDecorationLine: "line-through" },
  card: { flexDirection: "row", alignItems: "center", gap: 4, backgroundColor: "#f6f6f6" },
  about: { flex: 1, padding: 8, gap: 2 },
  note: { fontSize: 12, color: "#666" },
});

import { Played, useTimeline, useValue, type Workspace } from "@viiiv/client";
import { useWords } from "@viiiv/i18n";
import { ScrollView, StyleSheet, View } from "react-native";

import type { Editing } from "./editing";
import { useIsDeclared } from "./host";
import { NotesPanel } from "./NotesPanel";
import { PluginPanels } from "./PluginPanels";

type Props = { editing: Editing; isOnline: boolean };

// Stays below the rows, so that a person sees both.
export function BottomPanel({ editing, isOnline }: Props) {
  const t = useWords();
  const shown = useValue(editing.bottom);
  const label = {
    timeline: t.surfaces["bottom-panel"],
    issue: t.notes.issues,
    suggestion: t.notes.suggestions,
  };
  if (!shown) return null;
  return (
    <View accessibilityLabel={label[shown]} style={styles.panel}>
      {shown === "timeline" ? (
        <Timeline isOnline={isOnline} workspace={editing.workspace} />
      ) : (
        <NotesPanel editing={editing} isOnline={isOnline} key={shown} kind={shown} />
      )}
    </View>
  );
}

function Timeline({ workspace, isOnline }: { workspace: Workspace; isOnline: boolean }) {
  const isDeclared = useIsDeclared();
  const { played, moved } = useTimeline(workspace);
  const shown = { workspace: moved, isOnline, row: null };
  return (
    <Played value={played}>
      <ScrollView contentContainerStyle={styles.timeline} keyboardShouldPersistTaps="handled">
        {isDeclared("bottom-panel") && <PluginPanels {...shown} surface="bottom-panel" />}
        {isDeclared("timeline-track") && (
          <PluginPanels {...shown} shape="inline" surface="timeline-track" />
        )}
      </ScrollView>
    </Played>
  );
}

const styles = StyleSheet.create({
  panel: { height: "45%", borderTopWidth: 1, borderColor: "#ccc" },
  timeline: { padding: 8, gap: 16 },
});

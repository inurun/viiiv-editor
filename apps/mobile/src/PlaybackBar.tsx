import { formatClock, useValue, type Voices, type Workspace } from "@viiiv/client";
import { useWords } from "@viiiv/i18n";
import { Button, Pressable, ScrollView, StyleSheet, Text, View } from "react-native";

import type { Bottom, Editing } from "./editing";
import { useIsDeclared } from "./host";

// Plays the Script, makes what cannot be heard yet, and opens what is shown below the rows.
export function PlaybackBar({ editing, isOnline }: { editing: Editing; isOnline: boolean }) {
  const t = useWords();
  const { workspace, bottom } = editing;
  const { playback } = workspace;
  const voices = useValue(workspace.voices);
  const { issues, suggestions } = useValue(workspace.review);
  const isPlaying = useValue(playback.isPlaying);
  const shown = useValue(bottom);
  const isDeclared = useIsDeclared();
  const hasTimeline = isDeclared("bottom-panel") || isDeclared("timeline-track");
  const tabs: [Bottom, string][] = [
    ...(hasTimeline ? [["timeline", t.surfaces["bottom-panel"]] as [Bottom, string]] : []),
    ["issue", `${t.notes.issues} ${t.count(issues)}`],
    ["suggestion", `${t.notes.suggestions} ${t.count(suggestions)}`],
  ];
  return (
    <View style={styles.bar}>
      <View accessibilityLabel={t.playback.title} style={styles.line}>
        <Button
          disabled={!isOnline && !isPlaying}
          onPress={isPlaying ? playback.pause : playback.play}
          title={isPlaying ? t.playback.pause : t.playback.play}
        />
        <Button onPress={playback.stop} title={t.stop} />
        <Text style={styles.time}>
          <Position workspace={workspace} /> / {formatClock(voices?.lengthMs ?? 0)}
        </Text>
        {voices && <Making editing={editing} isOnline={isOnline} voices={voices} />}
      </View>
      <ScrollView
        contentContainerStyle={styles.tabs}
        horizontal
        keyboardShouldPersistTaps="handled"
        showsHorizontalScrollIndicator={false}
      >
        {tabs.map(([name, label]) => (
          <Pressable
            accessibilityRole="button"
            accessibilityState={{ expanded: name === shown }}
            key={name}
            onPress={() => bottom.set(name === shown ? null : name)}
            style={[styles.tab, name === shown && styles.chosen]}
          >
            <Text>{label}</Text>
          </Pressable>
        ))}
      </ScrollView>
    </View>
  );
}

// It changes many times a second, so nothing else does with it.
const Position = ({ workspace }: { workspace: Workspace }) =>
  formatClock(useValue(workspace.playback.position));

function Making({
  voices: { missing, making, failed },
  editing: { workspace, jump },
  isOnline,
}: {
  voices: Voices;
  editing: Editing;
  isOnline: boolean;
}) {
  const t = useWords();
  // Those that failed are tried again together with the others.
  const isRetry = failed !== null && failed.count === missing;
  return (
    <>
      {making && (
        <>
          <Text accessibilityLiveRegion="polite" style={styles.time}>
            {t.playback.made(making.done, making.total)}
          </Text>
          <Button
            disabled={!isOnline}
            onPress={workspace.stopVoices}
            title={t.playback.stopMaking}
          />
        </>
      )}
      {failed && (
        <Pressable
          accessibilityRole="button"
          onPress={() => jump({ index: failed.index, id: failed.row })}
          style={styles.failed}
        >
          <Text style={styles.reason}>{t.playback.voicesFailed(failed.count)}</Text>
          <Text numberOfLines={2} style={[styles.reason, styles.why]}>
            {t.say(failed.reason)}
          </Text>
        </Pressable>
      )}
      {missing > 0 && !making && (
        <Button
          disabled={!isOnline}
          onPress={() => void workspace.updateVoices()}
          title={isRetry ? t.retry : t.playback.update(missing)}
        />
      )}
    </>
  );
}

const styles = StyleSheet.create({
  bar: { borderTopWidth: 1, borderColor: "#ccc", paddingHorizontal: 4 },
  line: { flexDirection: "row", flexWrap: "wrap", alignItems: "center", gap: 4 },
  time: { fontSize: 12, color: "#666", fontVariant: ["tabular-nums"] },
  tabs: { alignItems: "center" },
  tab: { minHeight: 44, justifyContent: "center", paddingHorizontal: 12 },
  chosen: { backgroundColor: "#dde8f4" },
  failed: { minHeight: 44, flexShrink: 1, justifyContent: "center", paddingHorizontal: 4 },
  reason: { color: "crimson" },
  why: { fontSize: 12 },
});

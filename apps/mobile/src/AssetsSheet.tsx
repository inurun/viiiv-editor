import { findAssets, formatSize, splitPath, type Asset, type Media } from "@viiiv/client";
import { everywhere, useWords } from "@viiiv/i18n";
import { MAX_ASSET_BYTES, type RemoteHost } from "@viiiv/remote";
import { File, Paths } from "expo-file-system";
import { useEffect, useEffectEvent, useState } from "react";
import {
  Button,
  FlatList,
  Image,
  Pressable,
  StyleSheet,
  Text,
  TextInput,
  View,
} from "react-native";

import { Failure, useAction, useAnswer } from "./action";
import { play } from "./player";
import { Sheet } from "./Sheet";
import { Toggles } from "./TreeView";

const MARKS = { audio: "▶", image: "▣", video: "▤" };

export type AssetAccess = Pick<RemoteHost, "assets" | "asset">;

type Props = { host: AssetAccess; project: string; isOnline: boolean };

export function AssetsButton(props: Props) {
  const t = useWords();
  const [isOpen, setIsOpen] = useState(false);
  return (
    <>
      <Button onPress={() => setIsOpen(true)} title={t.assets} />
      <Sheet close={() => setIsOpen(false)} isOpen={isOpen} title={t.assets}>
        <Assets {...props} />
      </Sheet>
    </>
  );
}

// The files that a person has put into the folder of the Project.
function Assets({ host, project, isOnline }: Props) {
  const t = useWords();
  const [media, setMedia] = useState<Media | "all">("all");
  const [query, setQuery] = useState("");
  const [asked, setAsked] = useState(0);
  const [shown, setShown] = useState<Asset | null>(null);
  const action = useAction();
  const { answer, error } = useAnswer(() => host.assets(project), `${isOnline} ${asked}`);
  const filters: { value: Media | "all"; label: string }[] = [
    { value: "all", label: t.all },
    { value: "audio", label: t.files.audio },
    { value: "image", label: t.files.images },
    { value: "video", label: t.files.video },
  ];

  async function read({ path, bytes }: Asset, signal?: AbortSignal) {
    if (bytes > MAX_ASSET_BYTES) throw everywhere((words) => words.remote.assetTooLarge);
    return host.asset(project, path, signal);
  }

  function open(asset: Asset) {
    if (asset.media === "audio") action.run(() => play(() => read(asset), asset.path));
    else if (asset.media === "image") setShown(asset);
    else action.run(() => Promise.reject(everywhere((words) => words.mobile.videoOnPc)));
  }

  return (
    <View style={styles.assets}>
      <TextInput
        accessibilityLabel={t.header.searchAssets}
        autoCapitalize="none"
        autoCorrect={false}
        onChangeText={setQuery}
        placeholder={t.header.searchAssets}
        style={styles.input}
        value={query}
      />
      <View style={styles.wrap}>
        <Toggles
          label={t.files.kind}
          onPress={(next) => setMedia(next as Media | "all")}
          options={filters}
          values={[media]}
        />
        {/* Nothing tells of a file that a person has added in the folder meanwhile. */}
        <Button disabled={!isOnline} onPress={() => setAsked(asked + 1)} title={t.shop.refresh} />
      </View>
      <Failure error={error ?? action.error} />
      {!answer && error === null && <Text style={styles.note}>{t.loading}</Text>}
      {answer && (
        <FlatList
          data={findAssets(answer.files, media, query)}
          keyboardShouldPersistTaps="handled"
          keyExtractor={({ path }) => path}
          ListEmptyComponent={
            answer.files.length === 0 ? (
              <Text>
                {t.files.none}
                {"\n"}
                {t.files.noneNote}
              </Text>
            ) : (
              <Text>{t.nothingFound}</Text>
            )
          }
          ListFooterComponent={
            answer.isCut ? <Text style={styles.note}>{t.files.cut}</Text> : undefined
          }
          renderItem={({ item }) => (
            <Row asset={item} isDisabled={!isOnline || action.isPending} open={() => open(item)} />
          )}
        />
      )}
      <Sheet
        close={() => setShown(null)}
        isOpen={shown !== null}
        title={shown ? splitPath(shown.path).name : ""}
      >
        {shown && <Preview read={(signal) => read(shown, signal)} />}
      </Sheet>
    </View>
  );
}

function Row({
  asset: { path, media, bytes, editedMs },
  isDisabled,
  open,
}: {
  asset: Asset;
  isDisabled: boolean;
  open: () => void;
}) {
  const t = useWords();
  const { folder, name } = splitPath(path);
  const facts = [formatSize(bytes), ...(editedMs === null ? [] : [t.day(editedMs)])];
  return (
    <Pressable
      accessibilityLabel={media === "audio" ? t.files.play(name) : t.files.show(name)}
      accessibilityRole="button"
      accessibilityState={{ disabled: isDisabled }}
      disabled={isDisabled}
      onPress={open}
      style={styles.row}
    >
      <Text style={styles.icon}>{MARKS[media]}</Text>
      <View style={styles.about}>
        <Text numberOfLines={1}>{name}</Text>
        <Text numberOfLines={1} style={styles.note}>
          {[...(folder === "" ? [] : [folder]), ...facts].join(" · ")}
        </Text>
      </View>
    </Pressable>
  );
}

let previews = 0;

function Preview({ read }: { read: (signal: AbortSignal) => Promise<Uint8Array> }) {
  const t = useWords();
  const [uri, setUri] = useState<string | null>(null);
  const [error, setError] = useState<unknown>(null);
  const load = useEffectEvent(read);
  useEffect(() => {
    let file: File | null = null;
    const closing = new AbortController();
    const { signal } = closing;
    load(signal).then(
      (bytes) => {
        if (signal.aborted) return;
        // The name decides nothing here, and a new one is never mistaken for an old image.
        file = new File(Paths.cache, `asset-${++previews}`);
        file.create({ overwrite: true });
        file.write(bytes);
        setUri(file.uri);
      },
      (reason: unknown) => {
        if (!signal.aborted) setError(reason);
      },
    );
    return () => {
      closing.abort();
      file?.delete();
    };
  }, []);
  return (
    <View style={styles.preview}>
      <Failure error={error} />
      {uri === null && error === null && <Text style={styles.note}>{t.loading}</Text>}
      {uri !== null && error === null && (
        <Image
          onError={() => setError(everywhere((words) => words.files.unreadable))}
          resizeMode="contain"
          source={{ uri }}
          style={styles.image}
        />
      )}
    </View>
  );
}

const styles = StyleSheet.create({
  assets: { flex: 1, paddingHorizontal: 16, gap: 8 },
  input: { minHeight: 44, borderWidth: 1, borderColor: "#ccc", padding: 8 },
  wrap: { flexDirection: "row", flexWrap: "wrap", alignItems: "center", gap: 4 },
  row: { minHeight: 52, flexDirection: "row", alignItems: "center", gap: 8 },
  icon: { width: 28, textAlign: "center" },
  about: { flex: 1, gap: 2 },
  note: { fontSize: 12, color: "#666", fontVariant: ["tabular-nums"] },
  preview: { flex: 1, padding: 16 },
  image: { flex: 1 },
});

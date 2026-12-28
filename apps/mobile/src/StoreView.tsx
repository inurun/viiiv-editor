import {
  APP_UPDATE_NOTE,
  byTier,
  describe,
  describeApp,
  describeCatalog,
  describeMove,
  REMOVAL_NOTE,
  THIRD_PARTY_WARNING,
  TIERS,
  tierOf,
  useValue,
  type AppStatus,
  type Endpoint,
  type Manager,
  type Offer,
  type Plugin,
} from "@viiiv/client";
import type { RemoteHost } from "@viiiv/remote";
import { useState } from "react";
import {
  Alert,
  Button,
  Modal,
  Platform,
  ScrollView,
  StyleSheet,
  Text,
  TextInput,
  View,
} from "react-native";

export type StoreAccess = Pick<RemoteHost, "store" | "manager">;

function useAction() {
  const [isPending, setIsPending] = useState(false);
  const [error, setError] = useState("");
  function run(action: () => Promise<void>) {
    setIsPending(true);
    setError("");
    action()
      .catch((reason) => setError(String(reason)))
      .finally(() => setIsPending(false));
  }
  return { isPending, error, run };
}

const Failure = ({ error }: { error: string }) =>
  error !== "" && (
    <Text accessibilityRole="alert" style={styles.error}>
      {error}
    </Text>
  );

// Tells what is about to happen before it does.
const confirm = (label: string, note: string, run: () => void) =>
  Alert.alert(label, note, [
    { text: "やめる", style: "cancel" },
    { text: label, style: "destructive", onPress: run },
  ]);

export function StoreButton({ host, isOnline }: { host: StoreAccess; isOnline: boolean }) {
  const [isOpen, setIsOpen] = useState(false);
  const store = useValue(host.store);
  const waiting = store?.plugins.filter((plugin) => plugin.isEnabled && plugin.pending.length > 0);
  const count = waiting?.length ?? 0;

  function open() {
    setIsOpen(true);
    // Nothing is asked before a person looks. The store shows why it failed.
    if (isOnline && store?.catalog.state === "unread") host.manager.refresh().catch(() => {});
  }

  return (
    <>
      <Button
        disabled={!store}
        onPress={open}
        title={count > 0 ? `Plugin（許可待ち ${count}）` : "Plugin"}
      />
      <Modal
        animationType="slide"
        onRequestClose={() => setIsOpen(false)}
        presentationStyle="pageSheet"
        visible={isOpen}
      >
        <View style={styles.header}>
          <Text accessibilityRole="header" style={styles.title}>
            Plugin ストアと更新
          </Text>
          <Button onPress={() => setIsOpen(false)} title="閉じる" />
        </View>
        <StoreView host={host} isOnline={isOnline} />
      </Modal>
    </>
  );
}

function StoreView({ host, isOnline }: { host: StoreAccess; isOnline: boolean }) {
  const store = useValue(host.store);
  const refresh = useAction();
  if (!store) return null;
  const { manager } = host;
  const { app, plugins, offers, catalog } = store;
  return (
    <ScrollView
      automaticallyAdjustKeyboardInsets
      contentContainerStyle={styles.store}
      keyboardShouldPersistTaps="handled"
    >
      {!isOnline && <Text accessibilityRole="alert">PC に接続していません。</Text>}
      <View
        pointerEvents={isOnline ? "auto" : "none"}
        style={[styles.store, !isOnline && styles.old]}
      >
        <Button
          disabled={refresh.isPending}
          onPress={() => refresh.run(manager.refresh)}
          title={refresh.isPending ? "確認しています…" : "更新を確認"}
        />
        <Failure error={refresh.error} />
        <AppSection app={app} manager={manager} />
        <Text accessibilityRole="header" style={styles.title}>
          入っている Plugin
        </Text>
        {plugins.map((plugin) => (
          <Installed key={plugin.id} manager={manager} plugin={plugin} />
        ))}
        <Text accessibilityRole="header" style={styles.title}>
          入れられる Plugin
        </Text>
        <Text>{describeCatalog(catalog)}</Text>
        {byTier(offers).map((group) => (
          <View key={group.tier} style={styles.group}>
            <Text style={styles.name}>{TIERS[group.tier]}</Text>
            {group.offers.map((offer) => (
              <OfferView key={offer.id} manager={manager} offer={offer} />
            ))}
          </View>
        ))}
        <Sideload manager={manager} />
      </View>
    </ScrollView>
  );
}

function AppSection({ app, manager }: { app: AppStatus; manager: Manager }) {
  const update = useAction();
  return (
    <View style={styles.group}>
      <Text accessibilityRole="header" style={styles.title}>
        PC の viiiv {app.version}
      </Text>
      <Text>{describeApp(app)}</Text>
      {app.state === "available" && (
        <>
          {app.release.notes !== "" && <Text>{app.release.notes}</Text>}
          <Button
            disabled={update.isPending}
            onPress={() =>
              confirm("更新する", APP_UPDATE_NOTE, () =>
                update.run(() => manager.updateApp(app.release.version)),
              )
            }
            title={`${app.release.version} に更新`}
          />
        </>
      )}
      <Failure error={update.error} />
    </View>
  );
}

function InstallButton({
  offer,
  label,
  manager,
}: {
  offer: Offer;
  label: string;
  manager: Manager;
}) {
  const install = useAction();
  const run = () => install.run(() => manager.install(offer));
  return (
    <>
      <Button
        disabled={install.isPending}
        onPress={() =>
          offer.tier === "third-party" ? confirm("入れる", THIRD_PARTY_WARNING, run) : run()
        }
        title={install.isPending ? "処理しています…" : label}
      />
      <Failure error={install.error} />
    </>
  );
}

function OfferView({ offer, manager }: { offer: Offer; manager: Manager }) {
  const { id, name, version, description } = offer;
  return (
    <View style={styles.item}>
      <Text>
        {name} {version}
      </Text>
      <Text style={styles.detail}>{id}</Text>
      <Text style={styles.detail}>{description}</Text>
      <InstallButton label={`${name} を入れる`} manager={manager} offer={offer} />
    </View>
  );
}

function Sideload({ manager }: { manager: Manager }) {
  const [from, setFrom] = useState("");
  const install = useAction();
  return (
    <View style={styles.group}>
      <Text accessibilityRole="header" style={styles.title}>
        ストア外から入れる
      </Text>
      <TextInput
        accessibilityLabel="Plugin の場所"
        autoCapitalize="none"
        autoCorrect={false}
        onChangeText={setFrom}
        placeholder="https://… か、PC の .wasm のフルパス"
        style={styles.input}
        value={from}
      />
      <Button
        disabled={install.isPending || from.trim() === ""}
        onPress={() =>
          confirm("入れる", THIRD_PARTY_WARNING, () => install.run(() => manager.sideload(from)))
        }
        title={install.isPending ? "処理しています…" : "ストア外から入れる"}
      />
      <Failure error={install.error} />
    </View>
  );
}

export function Approval({ plugin, manager }: { plugin: Plugin; manager: Manager }) {
  const approve = useAction();
  if (plugin.pending.length === 0) return null;
  return (
    <View style={styles.approval}>
      <Text>次の許可が必要です。</Text>
      {plugin.pending.map((capability) => (
        <Text key={JSON.stringify(capability)}>・{describe(capability, plugin.endpoints)}</Text>
      ))}
      <Button
        disabled={approve.isPending}
        onPress={() => approve.run(() => manager.approve(plugin.id, plugin.pending))}
        title="許可する"
      />
      <Failure error={approve.error} />
    </View>
  );
}

function Installed({ plugin, manager }: { plugin: Plugin; manager: Manager }) {
  const change = useAction();
  const { id, tier, version, isEnabled, approved, endpoints, update, movedTo } = plugin;
  return (
    <View style={styles.item}>
      <Text>
        {id} {version}（{tierOf(plugin)}）
      </Text>
      <View style={styles.actions}>
        <Button
          disabled={change.isPending}
          onPress={() => change.run(() => manager.enable(id, !isEnabled))}
          title={isEnabled ? "無効にする" : "有効にする"}
        />
        {tier !== "built-in" && (
          <Button
            disabled={change.isPending}
            onPress={() =>
              confirm("削除", REMOVAL_NOTE, () => change.run(() => manager.remove(id)))
            }
            title="削除"
          />
        )}
        {approved.length > 0 && (
          <Button
            disabled={change.isPending}
            onPress={() => change.run(() => manager.revoke(id))}
            title="許可を取り消す"
          />
        )}
      </View>
      {update && (
        <InstallButton label={`${update.version} に更新`} manager={manager} offer={update} />
      )}
      {movedTo && <Text>{describeMove(movedTo)}</Text>}
      {isEnabled && <Approval manager={manager} plugin={plugin} />}
      {isEnabled &&
        endpoints.map((endpoint) => (
          <Origin
            endpoint={endpoint}
            // A new field shows the origin that the Host made of the input.
            key={`${endpoint.name} ${endpoint.origin}`}
            set={(origin) => change.run(() => manager.setOrigin(id, endpoint.name, origin))}
          />
        ))}
      <Failure error={change.error} />
    </View>
  );
}

function Origin({ endpoint, set }: { endpoint: Endpoint; set: (origin: string | null) => void }) {
  const { name, origin, declared } = endpoint;
  const [input, setInput] = useState(origin);
  return (
    <View>
      <Text style={styles.detail}>接続先（{name}）</Text>
      <TextInput
        accessibilityLabel={`接続先（${name}）`}
        autoCapitalize="none"
        autoCorrect={false}
        onChangeText={setInput}
        placeholder={declared}
        style={styles.input}
        value={input}
      />
      <Button
        disabled={input.trim() === origin}
        onPress={() => set(input.trim() === "" ? null : input.trim())}
        title="接続先を変更"
      />
    </View>
  );
}

const styles = StyleSheet.create({
  header: {
    flexDirection: "row",
    alignItems: "center",
    justifyContent: "space-between",
    padding: 16,
    // The sheet covers the whole screen on Android.
    paddingTop: Platform.OS === "android" ? 48 : 16,
  },
  store: { gap: 16, paddingHorizontal: 8, paddingBottom: 32 },
  old: { opacity: 0.5 },
  title: { fontSize: 16, fontWeight: "bold" },
  name: { fontWeight: "bold" },
  detail: { fontSize: 12, color: "#666" },
  group: { gap: 8 },
  item: { gap: 4, padding: 8, borderWidth: 1, borderColor: "#ccc" },
  actions: { flexDirection: "row", flexWrap: "wrap" },
  approval: { gap: 4, padding: 8, borderWidth: 1, borderColor: "#c80" },
  input: { borderWidth: 1, borderColor: "#ccc", padding: 8 },
  error: { color: "crimson" },
});

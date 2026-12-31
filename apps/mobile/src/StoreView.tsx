import {
  byTier,
  describe,
  describeApp,
  describeCatalog,
  isUnasked,
  runsCommand,
  tierOf,
  useAsking,
  useValue,
  type AppStatus,
  type Endpoint,
  type Login,
  type Manager,
  type Offer,
  type Plugin,
  type Program,
} from "@viiiv/client";
import { useWords } from "@viiiv/i18n";
import type { RemoteHost } from "@viiiv/remote";
import { useState } from "react";
import { Button, ScrollView, StyleSheet, Text, TextInput, View } from "react-native";

import { confirm, Failure, useAction } from "./action";
import { Sheet } from "./Sheet";

export type StoreAccess = Pick<RemoteHost, "store" | "manager">;

export function StoreButton({
  host,
  isOnline,
  isHidden = false,
}: {
  host: StoreAccess;
  isOnline: boolean;
  isHidden?: boolean;
}) {
  const t = useWords();
  const [isOpen, setIsOpen] = useState(false);
  const store = useValue(host.store);
  const waiting = store?.plugins.filter((plugin) => plugin.isEnabled && plugin.pending.length > 0);
  const count = waiting?.length ?? 0;

  function open() {
    setIsOpen(true);
    // Nothing is asked before a person looks. The store shows why it failed.
    if (isOnline && store && isUnasked(store)) host.manager.refresh().catch(() => {});
  }

  return (
    <>
      {!isHidden && (
        <Button
          disabled={!store}
          onPress={open}
          title={count > 0 ? t.mobile.pluginsWaiting(count) : t.plugins}
        />
      )}
      <Sheet close={() => setIsOpen(false)} isOpen={isOpen} title={t.mobile.storeTitle}>
        <StoreView host={host} isOnline={isOnline} />
      </Sheet>
    </>
  );
}

// Asks for what a plugin needs as soon as it is installed or updated.
function AccessSheet({
  plugin,
  manager,
  isUpdated,
  close,
}: {
  plugin: Plugin;
  manager: Manager;
  isUpdated: boolean;
  close: () => void;
}) {
  const t = useWords();
  return (
    <Sheet close={close} isOpen title={t.say(plugin.name)}>
      <ScrollView contentContainerStyle={styles.store}>
        {isUpdated && <Text>{t.access.updatedNote}</Text>}
        <Approval isUpdated={isUpdated} manager={manager} plugin={plugin} />
        {plugin.approved.length > 0 && <Allowed plugin={plugin} title={t.access.allowedBefore} />}
      </ScrollView>
    </Sheet>
  );
}

const Allowed = ({ plugin, title }: { plugin: Plugin; title: string }) => {
  const t = useWords();
  return (
    <View>
      <Text style={styles.detail}>{title}</Text>
      {plugin.approved.map((capability) => (
        <Text key={JSON.stringify(capability)} style={styles.detail}>
          • {describe(t, capability, plugin)}
        </Text>
      ))}
    </View>
  );
};

function StoreView({ host, isOnline }: { host: StoreAccess; isOnline: boolean }) {
  const t = useWords();
  const store = useValue(host.store);
  const refresh = useAction();
  const { asking, isUpdated, ask, finish } = useAsking(store?.plugins);
  if (!store) return null;
  const { manager } = host;
  const { app, plugins, offers, catalog } = store;
  return (
    <ScrollView
      automaticallyAdjustKeyboardInsets
      contentContainerStyle={styles.store}
      keyboardShouldPersistTaps="handled"
    >
      {!isOnline && <Text accessibilityRole="alert">{t.mobile.notConnected}</Text>}
      <View
        pointerEvents={isOnline ? "auto" : "none"}
        style={[styles.store, !isOnline && styles.old]}
      >
        <Button
          disabled={refresh.isPending}
          onPress={() => refresh.run(manager.refresh)}
          title={refresh.isPending ? t.mobile.checking : t.app.check}
        />
        <Failure error={refresh.error} />
        <AppSection app={app} manager={manager} />
        <Text accessibilityRole="header" style={styles.title}>
          {t.mobile.installedPlugins}
        </Text>
        {plugins.map((plugin) => (
          <Installed
            key={plugin.id}
            manager={manager}
            onUpdated={(update) => ask(update, true)}
            plugin={plugin}
          />
        ))}
        <Text accessibilityRole="header" style={styles.title}>
          {t.mobile.availablePlugins}
        </Text>
        <Text>{describeCatalog(t, catalog)}</Text>
        {byTier(offers).map((group) => (
          <View key={group.tier} style={styles.group}>
            <Text style={styles.name}>{t.tiers[group.tier]}</Text>
            {group.offers.map((offer) => (
              <OfferView
                key={offer.id}
                manager={manager}
                offer={offer}
                onInstalled={(installed) => ask(installed, false)}
              />
            ))}
          </View>
        ))}
        <Sideload manager={manager} />
        {asking && (
          <AccessSheet close={finish} isUpdated={isUpdated} manager={manager} plugin={asking} />
        )}
      </View>
    </ScrollView>
  );
}

function AppSection({ app, manager }: { app: AppStatus; manager: Manager }) {
  const t = useWords();
  const update = useAction();
  return (
    <View style={styles.group}>
      <Text accessibilityRole="header" style={styles.title}>
        {t.mobile.viiivOnPc(app.version)}
      </Text>
      <Text>{describeApp(t, app)}</Text>
      {app.state === "available" && (
        <>
          {app.release.notes !== "" && <Text>{app.release.notes}</Text>}
          <Button
            disabled={update.isPending}
            onPress={() =>
              confirm(t.plugin.update, t.app.updateNote, () =>
                update.run(() => manager.updateApp(app.release.version)),
              )
            }
            title={t.updateTo(app.release.version)}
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
  onInstalled,
}: {
  offer: Offer;
  label: string;
  manager: Manager;
  onInstalled: (offer: Offer) => void;
}) {
  const t = useWords();
  const install = useAction();
  const run = () => install.run(() => manager.install(offer).then(() => onInstalled(offer)));
  return (
    <>
      <Button
        disabled={install.isPending}
        onPress={() =>
          offer.tier === "third-party" ? confirm(t.install, t.shop.thirdPartyWarning, run) : run()
        }
        title={install.isPending ? t.working : label}
      />
      <Failure error={install.error} />
    </>
  );
}

function OfferView({
  offer,
  manager,
  onInstalled,
}: {
  offer: Offer;
  manager: Manager;
  onInstalled: (offer: Offer) => void;
}) {
  const t = useWords();
  const { id, name, version, description } = offer;
  return (
    <View style={styles.item}>
      <Text>
        {t.say(name)} {version}
      </Text>
      <Text style={styles.detail}>{id}</Text>
      <Text style={styles.detail}>{t.say(description)}</Text>
      <InstallButton
        label={t.mobile.installOf(t.say(name))}
        manager={manager}
        offer={offer}
        onInstalled={onInstalled}
      />
    </View>
  );
}

function Sideload({ manager }: { manager: Manager }) {
  const t = useWords();
  const [from, setFrom] = useState("");
  const install = useAction();
  return (
    <View style={styles.group}>
      <Text accessibilityRole="header" style={styles.title}>
        {t.shop.installFrom}
      </Text>
      <TextInput
        accessibilityLabel={t.mobile.pluginLocation}
        autoCapitalize="none"
        autoCorrect={false}
        onChangeText={setFrom}
        placeholder={t.shop.fileOrUrlHint}
        style={styles.input}
        value={from}
      />
      <Button
        disabled={install.isPending || from.trim() === ""}
        onPress={() =>
          confirm(t.install, t.shop.thirdPartyWarning, () =>
            install.run(() => manager.sideload(from)),
          )
        }
        title={install.isPending ? t.working : t.install}
      />
      <Failure error={install.error} />
    </View>
  );
}

export function Approval({
  plugin,
  manager,
  isUpdated = false,
}: {
  plugin: Plugin;
  manager: Manager;
  isUpdated?: boolean;
}) {
  const t = useWords();
  const approve = useAction();
  if (plugin.pending.length === 0) return null;
  return (
    <View style={styles.approval}>
      <Text>
        {isUpdated || plugin.approved.length > 0 ? t.access.titleNew : t.mobile.neededAccess}
      </Text>
      {plugin.pending.map((capability) => (
        <Text key={JSON.stringify(capability)}>• {describe(t, capability, plugin)}</Text>
      ))}
      {runsCommand(plugin.pending) && (
        <Text accessibilityRole="alert" style={styles.warning}>
          {t.access.commandWarning}
        </Text>
      )}
      <Button
        disabled={approve.isPending}
        onPress={() => approve.run(() => manager.approve(plugin.id, plugin.pending))}
        title={t.access.allow}
      />
      <Failure error={approve.error} />
    </View>
  );
}

function Installed({
  plugin,
  manager,
  onUpdated,
}: {
  plugin: Plugin;
  manager: Manager;
  onUpdated: (update: Offer) => void;
}) {
  const t = useWords();
  const change = useAction();
  const { id, tier, version, isEnabled, approved, endpoints, programs, update, movedTo } = plugin;
  return (
    <View style={styles.item}>
      <Text>
        {t.say(plugin.name)} {t.aside(version, tierOf(t, plugin))}
      </Text>
      <Text style={styles.detail}>{id}</Text>
      <Text style={styles.detail}>{t.say(plugin.description)}</Text>
      <View style={styles.actions}>
        <Button
          disabled={change.isPending}
          onPress={() => change.run(() => manager.enable(id, !isEnabled))}
          title={isEnabled ? t.mobile.disable : t.mobile.enable}
        />
        {tier !== "built-in" && (
          <Button
            disabled={change.isPending}
            onPress={() =>
              confirm(t.remove, t.shop.removalNote, () => change.run(() => manager.remove(id)))
            }
            title={t.remove}
          />
        )}
        {approved.length > 0 && (
          <Button
            disabled={change.isPending}
            onPress={() => change.run(() => manager.revoke(id))}
            title={t.access.revoke}
          />
        )}
      </View>
      {update && (
        <InstallButton
          label={t.updateTo(update.version)}
          manager={manager}
          offer={update}
          onInstalled={onUpdated}
        />
      )}
      {approved.length > 0 && <Allowed plugin={plugin} title={t.access.title} />}
      {movedTo && <Text>{t.shop.moved(t.tiers[movedTo])}</Text>}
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
      {isEnabled &&
        programs.map((program) => (
          <ProgramField
            key={`${program.name} ${program.chosen}`}
            program={program}
            set={(path) => change.run(() => manager.setProgram(id, program.name, path))}
          />
        ))}
      {isEnabled &&
        endpoints.map((endpoint) => (
          <LoginFields
            endpoint={endpoint}
            key={`login ${endpoint.name} ${endpoint.origin}`}
            set={(login) => manager.setLogin(id, endpoint.name, login)}
          />
        ))}
      <Failure error={change.error} />
    </View>
  );
}

function LoginFields({
  endpoint: { name, origin, login },
  set,
}: {
  endpoint: Endpoint;
  set: (login: Login | null) => Promise<void>;
}) {
  const t = useWords();
  const change = useAction();
  const [user, setUser] = useState(login?.user ?? "");
  const [password, setPassword] = useState("");
  if (!login) return null;
  const field = {
    autoCapitalize: "none",
    autoCorrect: false,
    style: styles.input,
  } as const;
  return (
    <View>
      <Text style={styles.detail}>{t.plugin.login(name)}</Text>
      <Text style={styles.detail}>
        {login.user !== null && `${t.plugin.loginSet(login.user)} `}
        {t.plugin.loginNote(origin)}
      </Text>
      <TextInput
        {...field}
        accessibilityLabel={t.plugin.user}
        onChangeText={setUser}
        placeholder={t.plugin.user}
        value={user}
      />
      <TextInput
        {...field}
        accessibilityLabel={t.plugin.password}
        onChangeText={setPassword}
        placeholder={t.plugin.password}
        secureTextEntry
        value={password}
      />
      <Button
        disabled={change.isPending || user.trim() === "" || password === ""}
        onPress={() =>
          change.run(() => set({ user: user.trim(), password }).then(() => setPassword("")))
        }
        title={t.mobile.changeLogin}
      />
      {login.user !== null && (
        <Button
          disabled={change.isPending}
          onPress={() => change.run(() => set(null))}
          title={t.plugin.forgetLogin}
        />
      )}
      <Failure error={change.error} />
    </View>
  );
}

function Origin({ endpoint, set }: { endpoint: Endpoint; set: (origin: string | null) => void }) {
  const t = useWords();
  const { name, origin, declared } = endpoint;
  const [input, setInput] = useState(origin);
  return (
    <View>
      <Text style={styles.detail}>{t.plugin.address(name)}</Text>
      <TextInput
        accessibilityLabel={t.plugin.address(name)}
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
        title={t.mobile.changeAddress}
      />
    </View>
  );
}

function ProgramField({
  program: { name, usual, chosen },
  set,
}: {
  program: Program;
  set: (path: string | null) => void;
}) {
  const t = useWords();
  const [input, setInput] = useState(chosen ?? "");
  return (
    <View>
      <Text style={styles.detail}>{t.plugin.program(name)}</Text>
      <TextInput
        accessibilityLabel={t.plugin.program(name)}
        autoCapitalize="none"
        autoCorrect={false}
        onChangeText={setInput}
        placeholder={usual ?? t.plugin.programHint}
        style={styles.input}
        value={input}
      />
      <Button
        disabled={input.trim() === (chosen ?? "")}
        onPress={() => set(input.trim() === "" ? null : input.trim())}
        title={t.mobile.changeProgram}
      />
    </View>
  );
}

const styles = StyleSheet.create({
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
  warning: { color: "crimson", fontWeight: "bold" },
});

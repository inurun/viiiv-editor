import { useValue, type ScriptKey } from "@viiiv/client";
import type { Access, RemoteHost, SharedProject } from "@viiiv/remote";
import { useState } from "react";
import { Button, Pressable, ScrollView, StyleSheet, Text, TextInput, View } from "react-native";

import { Failure, useAction } from "./action";
import { Sheet } from "./Sheet";

export type ScriptAccess = Pick<
  RemoteHost,
  "access" | "workspace" | "open" | "createScript" | "createProject"
>;

const NO_ACCESS: Access = { role: "guest", canCreateProjects: false, projects: [] };

// Shows which Script is open, and lets a person go to another one or make it.
export function ScriptButton({ host, isOnline }: { host: ScriptAccess; isOnline: boolean }) {
  const [isOpen, setIsOpen] = useState(false);
  const { projects, canCreateProjects } = useValue(host.access) ?? NO_ACCESS;
  const at = useValue(host.workspace)?.at;
  const project = projects.find(({ id }) => id === at?.projectId);
  const title = at ? `${project?.name ?? ""} / ${at.scriptId}` : "Script を選ぶ";
  const close = () => setIsOpen(false);

  return (
    <>
      <Button onPress={() => setIsOpen(true)} title={`${title} ▾`} />
      <Sheet close={close} isOpen={isOpen} title="Project と Script">
        <ScrollView contentContainerStyle={styles.list} keyboardShouldPersistTaps="handled">
          {projects.length === 0 && <Text>共有されている Script はありません。</Text>}
          {projects.map((shared) => (
            <Project
              at={at}
              close={close}
              host={host}
              isOnline={isOnline}
              key={shared.id}
              project={shared}
            />
          ))}
          {canCreateProjects && (
            <NewName
              create={host.createProject}
              done={close}
              isOnline={isOnline}
              label="新しい Project"
            />
          )}
        </ScrollView>
      </Sheet>
    </>
  );
}

function Project({
  project: { id: projectId, name, scripts, canCreateScripts },
  at,
  host,
  isOnline,
  close,
}: {
  project: SharedProject;
  at: ScriptKey | undefined;
  host: ScriptAccess;
  isOnline: boolean;
  close: () => void;
}) {
  return (
    <View style={styles.project}>
      <Text accessibilityRole="header" style={styles.name}>
        {name}
      </Text>
      {scripts.map((scriptId) => {
        const isShown = at?.projectId === projectId && at.scriptId === scriptId;
        return (
          <Pressable
            accessibilityRole="button"
            accessibilityState={{ selected: isShown, disabled: !isOnline }}
            disabled={!isOnline}
            key={scriptId}
            onPress={() => {
              host.open({ projectId, scriptId });
              close();
            }}
            style={[styles.script, isShown && styles.shown]}
          >
            <Text>{scriptId}</Text>
          </Pressable>
        );
      })}
      {canCreateScripts && (
        <NewName
          create={(script) => host.createScript(projectId, script)}
          done={close}
          isOnline={isOnline}
          label="新しい Script"
        />
      )}
    </View>
  );
}

function NewName({
  label,
  create,
  done,
  isOnline,
}: {
  label: string;
  create: (name: string) => Promise<void>;
  done: () => void;
  isOnline: boolean;
}) {
  const [name, setName] = useState("");
  const action = useAction();
  return (
    <View>
      <View style={styles.create}>
        <TextInput
          accessibilityLabel={`${label} の名前`}
          onChangeText={setName}
          placeholder={label}
          style={styles.input}
          value={name}
        />
        <Button
          accessibilityLabel={`${label} を作る`}
          disabled={!isOnline || action.isPending || name.trim() === ""}
          onPress={() =>
            action.run(async () => {
              await create(name.trim());
              setName("");
              done();
            })
          }
          title="作る"
        />
      </View>
      <Failure error={action.error} />
    </View>
  );
}

const styles = StyleSheet.create({
  list: { padding: 16, gap: 24 },
  project: { gap: 4 },
  name: { fontWeight: "bold" },
  script: { minHeight: 44, justifyContent: "center", paddingHorizontal: 8 },
  shown: { backgroundColor: "#dde8f4" },
  create: { flexDirection: "row", alignItems: "center", gap: 8 },
  input: { flex: 1, borderWidth: 1, borderColor: "#ccc", padding: 8 },
});

import {
  applyTemplate,
  arrangeScripts,
  createPanels,
  createSelection,
  formatLength,
  nameOnly,
  partsFound,
  SETTINGS_PAGE,
  templatesIn,
  usePanel,
  useSettled,
  useValue,
  type ScriptKey,
  type ScriptOrder,
  type ScriptView,
} from "@viiiv/client";
import { useWords } from "@viiiv/i18n";
import type { Access, RemoteHost, SharedProject } from "@viiiv/remote";
import { useState } from "react";
import { Button, Pressable, ScrollView, StyleSheet, Text, TextInput, View } from "react-native";

import { confirm, Failure, useAction, useAnswer } from "./action";
import { AssetsButton, type AssetAccess } from "./AssetsSheet";
import { NameForm } from "./NameForm";
import { Sheet } from "./Sheet";
import { Toggles } from "./TreeView";

export type ScriptAccess = AssetAccess &
  Pick<
    RemoteHost,
    | "access"
    | "workspace"
    | "store"
    | "open"
    | "createScript"
    | "createProject"
    | "describeScripts"
    | "renameScript"
    | "deleteScript"
    | "renameProject"
  >;

const NO_ACCESS: Access = { role: "guest", canCreateProjects: false, projects: [] };
// Has no panels, and stays so.
const NOBODY = createPanels(createSelection(), () => {});

// Shows which Script is open, and leads to all others.
export function ScriptButton({
  host,
  isOnline,
  isHidden = false,
}: {
  host: ScriptAccess;
  isOnline: boolean;
  isHidden?: boolean;
}) {
  const t = useWords();
  const [isOpen, setIsOpen] = useState(false);
  const { projects } = useValue(host.access) ?? NO_ACCESS;
  const at = useValue(host.workspace)?.at;
  const project = projects.find(({ id }) => id === at?.projectId);
  const title = at ? `${t.say(project?.name ?? "")} / ${at.scriptId}` : t.mobile.chooseScript;
  const close = () => setIsOpen(false);

  return (
    <>
      {!isHidden && <Button onPress={() => setIsOpen(true)} title={`${title} ▾`} />}
      <Sheet close={close} isOpen={isOpen} title={t.mobile.projectsAndScripts}>
        <Projects at={at} close={close} host={host} isOnline={isOnline} />
      </Sheet>
    </>
  );
}

type Props = {
  at: ScriptKey | undefined;
  host: ScriptAccess;
  isOnline: boolean;
  close: () => void;
};

// One Project is open at a time, because the Host reads all Scripts of it to tell about them.
function Projects({ at, host, isOnline, close }: Props) {
  const t = useWords();
  const { projects, canCreateProjects } = useValue(host.access) ?? NO_ACCESS;
  const [opened, setOpened] = useState<string | null>(() => {
    const current = projects.find(({ id }) => id === at?.projectId) ?? projects[0];
    return current?.id ?? null;
  });
  return (
    <ScrollView
      automaticallyAdjustKeyboardInsets
      contentContainerStyle={styles.list}
      keyboardShouldPersistTaps="handled"
    >
      {!isOnline && <Text accessibilityRole="alert">{t.mobile.notConnected}</Text>}
      {projects.length === 0 && <Text>{t.mobile.nothingShared}</Text>}
      {projects.map((project) => {
        const isOpened = project.id === opened;
        return (
          <View key={project.id} style={styles.project}>
            <Pressable
              accessibilityRole="button"
              accessibilityState={{ expanded: isOpened }}
              onPress={() => setOpened(isOpened ? null : project.id)}
              style={styles.line}
            >
              <Text style={styles.name}>
                {isOpened ? "▾" : "▸"} {t.say(project.name)}
              </Text>
              <Text style={project.isMissing ? styles.missing : styles.note}>
                {project.isMissing ? t.projectList.notFound : t.scripts(project.scripts.length)}
              </Text>
            </Pressable>
            {isOpened && (
              <Project at={at} close={close} host={host} isOnline={isOnline} project={project} />
            )}
          </View>
        );
      })}
      {canCreateProjects && (
        <NameForm
          isOnline={isOnline}
          label={t.projectList.create}
          take={async (name) => {
            await host.createProject(name);
            close();
          }}
        />
      )}
    </ScrollView>
  );
}

function Project({ project, at, host, isOnline, close }: Props & { project: SharedProject }) {
  const t = useWords();
  const { id: projectId, name, scripts, canCreateScripts, canOrganize } = project;
  const [query, setQuery] = useState("");
  const [order, setOrder] = useState<ScriptOrder>("edited");
  const [isRenaming, setIsRenaming] = useState(false);
  const asked = useSettled(query);
  const { answer, error } = useAnswer(
    async () => ({ views: await host.describeScripts(projectId, asked), query: asked }),
    JSON.stringify([asked, scripts, isOnline]),
  );
  // What is shown always belongs to one query, also while a person types the next one.
  const { views, query: answered } = answer ?? { views: scripts.map(nameOnly), query };
  // The names may be newer than the answer.
  const known = new Set(scripts);
  const found = arrangeScripts(
    views.filter(({ id }) => known.has(id)),
    answered,
    order,
  );
  return (
    <>
      {canOrganize && (
        <View style={styles.wrap}>
          <Button onPress={() => setIsRenaming(!isRenaming)} title={t.projectList.renameMenu} />
          <AssetsButton host={host} isOnline={isOnline} project={projectId} />
        </View>
      )}
      {isRenaming && (
        <NameForm
          initial={t.say(name)}
          isOnline={isOnline}
          label={t.projectList.projectName}
          submit={t.rename}
          take={async (next) => {
            await host.renameProject(projectId, next);
            setIsRenaming(false);
          }}
        />
      )}
      {canCreateScripts && (
        <NewScript close={close} host={host} isOnline={isOnline} project={projectId} />
      )}
      {scripts.length > 0 && (
        <>
          <TextInput
            accessibilityLabel={t.header.searchScripts}
            autoCapitalize="none"
            autoCorrect={false}
            onChangeText={setQuery}
            placeholder={t.header.searchScripts}
            style={styles.input}
            value={query}
          />
          <View style={styles.wrap}>
            <Toggles
              label={t.mobile.sortBy}
              onPress={(next) => setOrder(next as ScriptOrder)}
              options={[
                { value: "edited", label: t.scriptPage.edited },
                { value: "name", label: t.name },
              ]}
              values={[order]}
            />
          </View>
        </>
      )}
      <Failure error={error} />
      {found.length === 0 && (
        <Text style={styles.note}>{scripts.length === 0 ? t.shell.noScripts : t.nothingFound}</Text>
      )}
      {found.map((view) => (
        <Script
          canOrganize={canOrganize}
          host={host}
          isOnline={isOnline}
          isShown={at?.projectId === projectId && at.scriptId === view.id}
          key={view.id}
          open={() => {
            host.open({ projectId, scriptId: view.id });
            close();
          }}
          project={projectId}
          query={answered}
          view={view}
        />
      ))}
    </>
  );
}

function Script({
  view: { id, preview, lines, lengthMs, editedMs, speakers, found },
  query,
  project,
  isShown,
  canOrganize,
  host,
  isOnline,
  open,
}: {
  view: ScriptView;
  query: string;
  project: string;
  isShown: boolean;
  canOrganize: boolean;
  host: ScriptAccess;
  isOnline: boolean;
  open: () => void;
}) {
  const t = useWords();
  const [isMore, setIsMore] = useState(false);
  const removal = useAction();
  const key = { projectId: project, scriptId: id };
  const facts = [
    t.lines(lines),
    formatLength(lengthMs),
    ...(editedMs === null ? [] : [t.day(editedMs)]),
    ...(speakers.length > 0 ? [t.list(speakers.map(t.say))] : []),
  ];
  return (
    <View style={[styles.script, isShown && styles.shown]}>
      <View style={styles.line}>
        <Pressable
          accessibilityRole="button"
          accessibilityState={{ selected: isShown, disabled: !isOnline }}
          disabled={!isOnline}
          onPress={open}
          style={styles.open}
        >
          <Text>{id}</Text>
          {(found ?? preview) !== "" && (
            <Text numberOfLines={1} style={styles.note}>
              {found === null ? preview : <Found query={query} text={found} />}
            </Text>
          )}
          <Text numberOfLines={1} style={styles.note}>
            {facts.join(" · ")}
          </Text>
        </Pressable>
        {canOrganize && (
          <Pressable
            accessibilityLabel={t.projectList.moreAbout(id)}
            accessibilityRole="button"
            accessibilityState={{ expanded: isMore }}
            onPress={() => setIsMore(!isMore)}
            style={styles.more}
          >
            <Text>…</Text>
          </Pressable>
        )}
      </View>
      {isMore && (
        <>
          <NameForm
            initial={id}
            isOnline={isOnline}
            label={t.name}
            submit={t.rename}
            take={(to) => host.renameScript(key, to)}
          />
          <Button
            color="crimson"
            disabled={!isOnline || removal.isPending}
            onPress={() =>
              confirm(
                t.delete,
                t.scriptPage.deleteNote,
                () => removal.run(() => host.deleteScript(key)),
                t.scriptPage.deleteOf(id),
              )
            }
            title={t.projectList.deleteMenu}
          />
          <Failure error={removal.error} />
        </>
      )}
    </View>
  );
}

function Found({ text, query }: { text: string; query: string }) {
  const { before, part, after } = partsFound(text, query);
  return (
    <>
      {before}
      <Text style={styles.mark}>{part}</Text>
      {after}
    </>
  );
}

// A template is applied by its plugin to a Script that is there, so it is made first.
function NewScript({
  project,
  host,
  isOnline,
  close,
}: Pick<Props, "host" | "isOnline" | "close"> & { project: string }) {
  const t = useWords();
  const isOwner = useValue(host.store) !== null;
  const workspace = useValue(host.workspace);
  const panels = isOwner && workspace ? workspace.panels : NOBODY;
  const templates = templatesIn(usePanel(panels, SETTINGS_PAGE.surface, SETTINGS_PAGE.row));
  const [chosen, setChosen] = useState("");
  const template = templates.includes(chosen) ? chosen : "";
  return (
    <>
      <NameForm
        isOnline={isOnline}
        label={t.scriptPage.create}
        take={async (name) => {
          await host.createScript(project, name);
          const made = host.workspace.get();
          if (made && template !== "") applyTemplate(made, template);
          close();
        }}
      />
      {templates.length > 0 && (
        <View style={styles.wrap}>
          <Toggles
            label={t.scriptPage.templates}
            onPress={setChosen}
            options={[
              { value: "", label: t.scriptPage.blank },
              ...templates.map((name) => ({ value: name, label: name })),
            ]}
            values={[template]}
          />
        </View>
      )}
    </>
  );
}

const styles = StyleSheet.create({
  list: { padding: 16, paddingBottom: 48, gap: 16 },
  project: { gap: 8 },
  line: { flexDirection: "row", alignItems: "center", gap: 8 },
  wrap: { flexDirection: "row", flexWrap: "wrap", alignItems: "center", gap: 4 },
  name: { flex: 1, paddingVertical: 12, fontWeight: "bold" },
  note: { fontSize: 12, color: "#666", fontVariant: ["tabular-nums"] },
  missing: { fontSize: 12, color: "crimson" },
  script: { paddingHorizontal: 8 },
  open: { flex: 1, minHeight: 44, justifyContent: "center", paddingVertical: 6, gap: 2 },
  more: { width: 44, height: 44, alignItems: "center", justifyContent: "center" },
  shown: { backgroundColor: "#dde8f4" },
  mark: { fontWeight: "bold", backgroundColor: "#ffe08a" },
  input: { minHeight: 44, borderWidth: 1, borderColor: "#ccc", padding: 8 },
});

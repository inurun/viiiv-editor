import { type Role, type ScriptKey } from "@viiiv/client";
import { useWords, type Words } from "@viiiv/i18n";
import { useState } from "react";

import type { Grant, Project, Scope } from "../ipc";
import { Button } from "../ui/Button";
import { Select } from "../ui/Select";
import { Choice } from "../ui/ToggleGroup";

// Follows `may_create_script` and `may_create_project` of the Host.
function noteOf({ share }: Words, role: Role, scope: Scope["type"]) {
  if (scope === "scripts")
    return role === "guest" ? share.guestNoteOfScripts : share.ownerNoteOfScripts;
  return role === "guest" ? share.guestNote : share.ownerNote;
}

const optionsOf = <Value extends string>(names: Record<Value, string>) =>
  Object.entries<string>(names).map(([value, label]) => ({ value: value as Value, label }));

export function describeGrant(t: Words, { role, scope }: Grant, projects: readonly Project[]) {
  const nameOf = (id: string) =>
    t.say(projects.find((project) => project.id === id)?.name ?? t.none);
  const shared =
    scope.type === "allProjects"
      ? [t.share.scopes.allProjects]
      : scope.type === "projects"
        ? scope.ids.map(nameOf)
        : scope.ids.map(({ projectId, scriptId }) => `${nameOf(projectId)}/${scriptId}`);
  return `${t.roles[role]} · ${shared.length > 0 ? t.list(shared) : t.share.nothing}`;
}

const keyOf = ({ projectId, scriptId }: ScriptKey) => `${projectId}/${scriptId}`;

// Lets a person choose the role of a device and what is shared with it.
// Without `initial`, whoever gets less than everything is a guest until the person says otherwise.
export function GrantForm({
  initial,
  projects,
  label,
  submit,
  isDisabled = false,
}: {
  initial?: Grant;
  projects: readonly Project[];
  label: string;
  submit: (grant: Grant) => void;
  isDisabled?: boolean;
}) {
  const t = useWords();
  const given: Scope = initial?.scope ?? { type: "allProjects" };
  const [type, setType] = useState(given.type);
  const [chosenRole, setRole] = useState(initial?.role);
  const role = chosenRole ?? (type === "allProjects" ? "owner" : "guest");
  const [chosen, setChosen] = useState<ReadonlySet<string>>(
    new Set(
      given.type === "projects" ? given.ids : given.type === "scripts" ? given.ids.map(keyOf) : [],
    ),
  );

  const choices =
    type === "allProjects"
      ? []
      : projects.flatMap(({ id, name, scripts }) =>
          type === "projects"
            ? [{ key: id, text: t.say(name) }]
            : scripts.map((script) => ({
                key: `${id}/${script}`,
                text: `${t.say(name)}/${script}`,
              })),
        );
  const isChosen = choices.some(({ key }) => chosen.has(key));

  function toggle(key: string) {
    const next = new Set(chosen);
    if (!next.delete(key)) next.add(key);
    setChosen(next);
  }

  function scope(): Scope {
    if (type === "allProjects") return { type };
    if (type === "projects") {
      return { type, ids: projects.map(({ id }) => id).filter((id) => chosen.has(id)) };
    }
    const all = projects.flatMap(({ id: projectId, scripts }) =>
      scripts.map((scriptId) => ({ projectId, scriptId })),
    );
    return { type, ids: all.filter((key) => chosen.has(keyOf(key))) };
  }

  return (
    <form
      className="grant"
      onSubmit={(event) => {
        event.preventDefault();
        submit({ role, scope: scope() });
      }}
    >
      <Choice label={t.share.role} onChange={setRole} options={optionsOf(t.roles)} value={role} />
      <p className="note">{noteOf(t, role, type)}</p>
      <div className="title">
        <h3>{t.share.access}</h3>
        <Select
          label={t.share.access}
          onChange={(next) => setType(next as Scope["type"])}
          options={optionsOf(t.share.scopes)}
          value={type}
        />
      </div>
      {choices.length > 0 && (
        <ul aria-label={t.share.scopes[type]} className="box checks">
          {choices.map(({ key, text }) => (
            <li key={key}>
              <label>
                <input checked={chosen.has(key)} onChange={() => toggle(key)} type="checkbox" />
                {text}
              </label>
            </li>
          ))}
        </ul>
      )}
      <div className="actions">
        <Button
          disabled={isDisabled || (type !== "allProjects" && !isChosen)}
          look="strong"
          type="submit"
        >
          {label}
        </Button>
      </div>
    </form>
  );
}

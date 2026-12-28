import { ROLES, type Role, type ScriptKey } from "@viiiv/client";
import { useState } from "react";

import type { Grant, Project, Scope } from "./ipc";

export const EVERYTHING: Grant = { role: "owner", scope: { type: "allProjects" } };

const NOTES: Record<Role, string> = {
  owner: "Script の編集に加えて、Plugin・アカウントの管理と Project の作成ができます。",
  guest: "Script の編集と、Plugin の操作・再生だけができます。",
};

const SCOPES: Record<Scope["type"], string> = {
  allProjects: "すべての Project",
  projects: "選んだ Project",
  scripts: "選んだ Script だけ",
};

export function describeGrant({ role, scope }: Grant, projects: readonly Project[]) {
  const nameOf = (id: string) => projects.find((project) => project.id === id)?.name ?? "（なし）";
  const shared =
    scope.type === "allProjects"
      ? [SCOPES.allProjects]
      : scope.type === "projects"
        ? scope.ids.map(nameOf)
        : scope.ids.map(({ projectId, scriptId }) => `${nameOf(projectId)}/${scriptId}`);
  return `${ROLES[role]}：${shared.join("、") || "共有なし"}`;
}

const keyOf = ({ projectId, scriptId }: ScriptKey) => `${projectId}/${scriptId}`;

// Lets a person choose the role of a device and what is shared with it.
export function GrantForm({
  initial: { role: givenRole, scope: given },
  projects,
  label,
  submit,
  isDisabled = false,
}: {
  initial: Grant;
  projects: readonly Project[];
  label: string;
  submit: (grant: Grant) => void;
  isDisabled?: boolean;
}) {
  const [role, setRole] = useState(givenRole);
  const [type, setType] = useState(given.type);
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
            ? [{ key: id, text: name }]
            : scripts.map((script) => ({ key: `${id}/${script}`, text: `${name}/${script}` })),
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
      className="fields"
      onSubmit={(event) => {
        event.preventDefault();
        submit({ role, scope: scope() });
      }}
    >
      <label>
        役割
        <select name="role" onChange={({ target }) => setRole(target.value as Role)} value={role}>
          {Object.entries(ROLES).map(([value, text]) => (
            <option key={value} value={value}>
              {text}
            </option>
          ))}
        </select>
      </label>
      <p>{NOTES[role]}</p>
      <label>
        共有する範囲
        <select
          name="scope"
          onChange={({ target }) => setType(target.value as Scope["type"])}
          value={type}
        >
          {Object.entries(SCOPES).map(([value, text]) => (
            <option key={value} value={value}>
              {text}
            </option>
          ))}
        </select>
      </label>
      {choices.length > 0 && (
        <fieldset>
          <legend>{SCOPES[type]}</legend>
          {choices.map(({ key, text }) => (
            <label key={key}>
              <input checked={chosen.has(key)} onChange={() => toggle(key)} type="checkbox" />
              {text}
            </label>
          ))}
        </fieldset>
      )}
      <button disabled={isDisabled || (type !== "allProjects" && !isChosen)} type="submit">
        {label}
      </button>
    </form>
  );
}

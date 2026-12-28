import { ROLES, type Role, type ScriptKey } from "@viiiv/client";
import { useState } from "react";

import type { Grant, Project, Scope } from "./ipc";

// Follows `may_create_script` and `may_create_project` of the Host.
function noteOf(role: Role, scope: Scope["type"]) {
  const canCreate = scope !== "scripts";
  const edit = canCreate ? "Script の作成・編集" : "Script の編集";
  if (role === "guest") return `${edit}と、Plugin の操作・再生だけができます。`;
  return `${edit}に加えて、Plugin・アカウントの管理${canCreate ? "と Project の作成" : ""}ができます。この PC でプログラムを動かせるため、共有する範囲の外にも手が届きます。信頼できる自分の端末だけに選んでください。`;
}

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
      <p>{noteOf(role, type)}</p>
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

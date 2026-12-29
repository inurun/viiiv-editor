import { ROLES, type Role, type ScriptKey } from "@viiiv/client";
import { useState } from "react";

import type { Grant, Project, Scope } from "../ipc";
import { Button } from "../ui/Button";
import { Select } from "../ui/Select";
import { Choice } from "../ui/ToggleGroup";

// Follows `may_create_script` and `may_create_project` of the Host.
function noteOf(role: Role, scope: Scope["type"]) {
  const canCreate = scope !== "scripts";
  const edit = canCreate ? "Create, edit and play Scripts" : "Edit and play";
  if (role === "guest") return edit;
  return `${edit}. Manage Plugins and the account${canCreate ? ", create Projects" : ""}. Owners can run programs on this PC, so they reach beyond what you share. Choose this only for your own devices.`;
}

const SCOPES: Record<Scope["type"], string> = {
  allProjects: "All Projects",
  projects: "Selected Projects",
  scripts: "Selected Scripts",
};

const optionsOf = <Value extends string>(names: Record<Value, string>) =>
  Object.entries<string>(names).map(([value, label]) => ({ value: value as Value, label }));

export function describeGrant({ role, scope }: Grant, projects: readonly Project[]) {
  const nameOf = (id: string) => projects.find((project) => project.id === id)?.name ?? "None";
  const shared =
    scope.type === "allProjects"
      ? [SCOPES.allProjects]
      : scope.type === "projects"
        ? scope.ids.map(nameOf)
        : scope.ids.map(({ projectId, scriptId }) => `${nameOf(projectId)}/${scriptId}`);
  return `${ROLES[role]} · ${shared.join(", ") || "Nothing shared"}`;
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
      className="grant"
      onSubmit={(event) => {
        event.preventDefault();
        submit({ role, scope: scope() });
      }}
    >
      <Choice label="Role" onChange={setRole} options={optionsOf(ROLES)} value={role} />
      <p className="note">{noteOf(role, type)}</p>
      <div className="title">
        <h3>Access</h3>
        <Select
          label="Access"
          onChange={(next) => setType(next as Scope["type"])}
          options={optionsOf(SCOPES)}
          value={type}
        />
      </div>
      {choices.length > 0 && (
        <ul aria-label={SCOPES[type]} className="box checks">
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

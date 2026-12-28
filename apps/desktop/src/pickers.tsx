import { useMutation } from "@tanstack/react-query";
import { useState } from "react";

export const ScriptPicker = ({
  scripts,
  opened,
  open,
}: {
  scripts: readonly string[];
  opened: string | null;
  open: (script: string) => void;
}) => (
  <label>
    Script
    <select onChange={({ target }) => open(target.value)} value={opened ?? ""}>
      {(opened === null || !scripts.includes(opened)) && (
        <option disabled value={opened ?? ""}>
          {opened ?? "選んでください"}
        </option>
      )}
      {scripts.map((script) => (
        <option key={script}>{script}</option>
      ))}
    </select>
  </label>
);

// Makes something that needs nothing but a name.
export function NewName({
  label,
  create,
}: {
  label: string;
  create: (name: string) => Promise<void>;
}) {
  const [name, setName] = useState("");
  const action = useMutation({ mutationFn: create, onSuccess: () => setName("") });
  return (
    <form
      onSubmit={(event) => {
        event.preventDefault();
        action.mutate(name.trim());
      }}
    >
      <input
        aria-label={`${label} の名前`}
        onChange={(event) => setName(event.target.value)}
        placeholder={label}
        required
        value={name}
      />
      <button disabled={action.isPending} type="submit">
        作る
      </button>
      {action.error && <span role="alert">{String(action.error)}</span>}
    </form>
  );
}

import { useState } from "react";

import { useAction } from "../action";
import { Button } from "../ui/Button";
import { TextField } from "../ui/Field";
import { ErrorText } from "../ui/Notice";

// Makes something that needs nothing but a name, or another short text.
export function NameForm({
  label,
  placeholder,
  submit = "Create",
  initial = "",
  create,
}: {
  label: string;
  placeholder?: string;
  submit?: string;
  initial?: string;
  create: (name: string) => Promise<void>;
}) {
  const [name, setName] = useState(initial);
  const action = useAction();
  return (
    <form
      onSubmit={(event) => {
        event.preventDefault();
        action.mutate(
          async () => {
            await create(name.trim());
          },
          { onSuccess: () => setName("") },
        );
      }}
    >
      <TextField
        end={
          <Button disabled={action.isPending} type="submit">
            {submit}
          </Button>
        }
        label={label}
        onValueChange={setName}
        placeholder={placeholder}
        required
        value={name}
      />
      <ErrorText error={action.error} />
    </form>
  );
}

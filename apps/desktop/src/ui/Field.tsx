import { Field } from "@base-ui/react/field";
import type { ReactNode } from "react";

export const TextField = ({
  label,
  isLabelHidden = false,
  note,
  end,
  ...input
}: Field.Control.Props & {
  label: string;
  isLabelHidden?: boolean;
  note?: ReactNode;
  end?: ReactNode;
}) => (
  <Field.Root className="field">
    {!isLabelHidden && <Field.Label>{label}</Field.Label>}
    <div className="control">
      <Field.Control
        autoComplete="off"
        className="input"
        {...input}
        aria-label={isLabelHidden ? label : undefined}
      />
      {end}
    </div>
    {note && <Field.Description className="note">{note}</Field.Description>}
  </Field.Root>
);

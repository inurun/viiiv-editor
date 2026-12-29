import { AlertDialog } from "@base-ui/react/alert-dialog";
import { Dialog as BaseDialog } from "@base-ui/react/dialog";
import { useRef, type ReactElement, type ReactNode } from "react";

import { Button, CloseButton } from "./Button";

type DialogProps = {
  title: string;
  trigger?: ReactElement;
  isOpen?: boolean;
  onOpenChange?: (isOpen: boolean) => void;
  // Panes hold vertical tabs, and a sheet comes from below.
  shape?: "small" | "panes" | "sheet";
  // Stands next to the title.
  head?: ReactNode;
  children: ReactNode;
};

export function Dialog({
  title,
  trigger,
  isOpen,
  onOpenChange,
  shape = "small",
  head,
  children,
}: DialogProps) {
  const popup = useRef<HTMLDivElement>(null);
  // A small one that asks for something is ready for it.
  const findField = () =>
    (shape === "small" && popup.current?.querySelector<HTMLInputElement>(".body input.input")) ||
    true;
  return (
    <BaseDialog.Root onOpenChange={onOpenChange} open={isOpen}>
      {trigger && <BaseDialog.Trigger render={trigger} />}
      <BaseDialog.Portal>
        <BaseDialog.Backdrop className="backdrop" />
        <BaseDialog.Popup className={`dialog ${shape}`} initialFocus={findField} ref={popup}>
          <header>
            <BaseDialog.Title>{title}</BaseDialog.Title>
            {head}
            <BaseDialog.Close render={<CloseButton label="Close" />} />
          </header>
          <div className="body">{children}</div>
        </BaseDialog.Popup>
      </BaseDialog.Portal>
    </BaseDialog.Root>
  );
}

// Tells what is about to happen before it does.
export const Confirm = ({
  label,
  note,
  isIcon = false,
  isBusy = false,
  run,
}: {
  label: string;
  note: string;
  // Shows a cross in place of the label.
  isIcon?: boolean;
  isBusy?: boolean;
  run: () => void;
}) => (
  <AlertDialog.Root>
    {isIcon ? (
      <AlertDialog.Trigger render={<CloseButton disabled={isBusy} label={label} />} />
    ) : (
      <AlertDialog.Trigger render={<Button disabled={isBusy} />}>
        {isBusy ? "Working…" : label}
      </AlertDialog.Trigger>
    )}
    <AlertDialog.Portal>
      <AlertDialog.Backdrop className="backdrop" />
      <AlertDialog.Popup className="dialog small">
        <header>
          <AlertDialog.Title>{label}</AlertDialog.Title>
        </header>
        <div className="body">
          <AlertDialog.Description>{note}</AlertDialog.Description>
          <div className="actions">
            <AlertDialog.Close render={<Button />}>Cancel</AlertDialog.Close>
            <AlertDialog.Close onClick={run} render={<Button look="strong" />}>
              {label}
            </AlertDialog.Close>
          </div>
        </div>
      </AlertDialog.Popup>
    </AlertDialog.Portal>
  </AlertDialog.Root>
);

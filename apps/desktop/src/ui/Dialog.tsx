import { AlertDialog } from "@base-ui/react/alert-dialog";
import { Dialog as BaseDialog } from "@base-ui/react/dialog";
import { useWords } from "@viiiv/i18n";
import { useRef, type ReactElement, type ReactNode } from "react";

import { Button, CloseButton } from "./Button";

type DialogProps = {
  title: string;
  trigger?: ReactElement;
  isOpen?: boolean;
  onOpenChange?: (isOpen: boolean) => void;
  // Panes hold vertical tabs, a sheet comes from below, and a wide one has a list to choose from.
  shape?: "small" | "medium" | "wide" | "panes" | "sheet";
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
  const t = useWords();
  const popup = useRef<HTMLDivElement>(null);
  // A small one that asks for something is ready for it.
  const findField = () =>
    ((shape === "small" || shape === "wide") &&
      popup.current?.querySelector<HTMLElement>(".body .input:is(input, textarea)")) ||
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
            <BaseDialog.Close render={<CloseButton label={t.close} />} />
          </header>
          <div className="body">{children}</div>
        </BaseDialog.Popup>
      </BaseDialog.Portal>
    </BaseDialog.Root>
  );
}

type ConfirmProps = {
  label: string;
  note: string;
  run: () => void;
};

export const Confirm = ({
  label,
  note,
  isIcon = false,
  isBusy = false,
  run,
}: ConfirmProps & {
  // Shows a cross in place of the label.
  isIcon?: boolean;
  isBusy?: boolean;
}) => {
  const t = useWords();
  return (
    <ConfirmDialog
      label={label}
      note={note}
      run={run}
      trigger={
        isIcon ? (
          <CloseButton disabled={isBusy} label={label} />
        ) : (
          <Button disabled={isBusy}>{isBusy ? t.working : label}</Button>
        )
      }
    />
  );
};

// Tells what is about to happen before it does.
export const ConfirmDialog = ({
  title,
  label,
  note,
  run,
  trigger,
  isOpen,
  onOpenChange,
}: ConfirmProps & {
  title?: string;
  trigger?: ReactElement;
  isOpen?: boolean;
  onOpenChange?: (isOpen: boolean) => void;
}) => {
  const t = useWords();
  return (
    <AlertDialog.Root onOpenChange={onOpenChange} open={isOpen}>
      {trigger && <AlertDialog.Trigger render={trigger} />}
      <AlertDialog.Portal>
        <AlertDialog.Backdrop className="backdrop" />
        <AlertDialog.Popup className="dialog small">
          <header>
            <AlertDialog.Title>{title ?? label}</AlertDialog.Title>
          </header>
          <div className="body">
            <AlertDialog.Description>{note}</AlertDialog.Description>
            <div className="actions">
              <AlertDialog.Close render={<Button />}>{t.cancel}</AlertDialog.Close>
              <AlertDialog.Close onClick={run} render={<Button look="strong" />}>
                {label}
              </AlertDialog.Close>
            </div>
          </div>
        </AlertDialog.Popup>
      </AlertDialog.Portal>
    </AlertDialog.Root>
  );
};

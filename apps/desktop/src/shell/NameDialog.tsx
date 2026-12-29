import { useState, type ComponentProps, type ReactElement } from "react";

import { Dialog } from "../ui/Dialog";
import { NameForm } from "./NameForm";

// Closes once it is made.
export function NameDialog({
  title,
  trigger,
  create,
  ...form
}: ComponentProps<typeof NameForm> & { title: string; trigger: ReactElement }) {
  const [isOpen, setIsOpen] = useState(false);
  return (
    <Dialog isOpen={isOpen} onOpenChange={setIsOpen} title={title} trigger={trigger}>
      <NameForm
        {...form}
        create={async (name) => {
          await create(name);
          setIsOpen(false);
        }}
      />
    </Dialog>
  );
}

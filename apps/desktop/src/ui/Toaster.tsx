import { Toast } from "@base-ui/react/toast";
import { useWords } from "@viiiv/i18n";

import { CloseButton } from "./Button";

const manager = Toast.createToastManager();

// For what has no place of its own on the screen.
export const tell = (title: string, description?: string) =>
  void manager.add({ title, description, timeout: 10_000 });

// The same for what a person has to know. It stays until they close it.
export const tellToStay = (title: string, description: string) =>
  void manager.add({ title, description, timeout: 0 });

export function Toaster() {
  const t = useWords();
  return (
    <Toast.Provider toastManager={manager}>
      <Toast.Portal>
        <Toast.Viewport aria-label={t.header.notices} className="toaster">
          <Toasts />
        </Toast.Viewport>
      </Toast.Portal>
    </Toast.Provider>
  );
}

function Toasts() {
  const t = useWords();
  const { toasts } = Toast.useToastManager();
  return toasts.map((toast) => (
    <Toast.Root className="toast" key={toast.id} toast={toast}>
      <Toast.Content>
        <Toast.Title />
        <Toast.Description />
      </Toast.Content>
      <Toast.Close render={<CloseButton label={t.header.closeNotice} />} />
    </Toast.Root>
  ));
}

import { Toast } from "@base-ui/react/toast";

import { CloseButton } from "./Button";

const manager = Toast.createToastManager();

// For what has no place of its own on the screen.
export const tell = (title: string, description?: string) =>
  void manager.add({ title, description, timeout: 10_000 });

export const Toaster = () => (
  <Toast.Provider toastManager={manager}>
    <Toast.Portal>
      <Toast.Viewport className="toaster">
        <Toasts />
      </Toast.Viewport>
    </Toast.Portal>
  </Toast.Provider>
);

function Toasts() {
  const { toasts } = Toast.useToastManager();
  return toasts.map((toast) => (
    <Toast.Root className="toast" key={toast.id} toast={toast}>
      <Toast.Content>
        <Toast.Title />
        <Toast.Description />
      </Toast.Content>
      <Toast.Close render={<CloseButton label="Close notice" />} />
    </Toast.Root>
  ));
}

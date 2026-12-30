import { useWords } from "@viiiv/i18n";
import type { ReactNode } from "react";

// A state that lasts, over the screen that it is about.
export const Banner = ({ children }: { children: ReactNode }) => (
  <div className="banner" role="status">
    {children}
  </div>
);

export const EmptyState = ({ title, children }: { title: string; children?: ReactNode }) => (
  <div className="empty">
    <p>{title}</p>
    {children}
  </div>
);

export const ErrorText = ({ error }: { error: unknown }) => {
  const t = useWords();
  return error === null || error === undefined || error === "" ? null : (
    <p role="alert">{t.why(error)}</p>
  );
};

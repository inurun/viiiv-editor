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

export const ErrorText = ({ error }: { error: unknown }) =>
  error === null || error === undefined || error === "" ? null : (
    <p role="alert">{error instanceof Error ? error.message : String(error)}</p>
  );

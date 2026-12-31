import { initialOf } from "@viiiv/client";

// A person or a character where a name does not fit.
export const Initial = ({ name }: { name: string }) => (
  <span aria-label={name} className="avatar" role="img" title={name}>
    {initialOf(name)}
  </span>
);

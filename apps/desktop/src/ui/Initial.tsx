// `Speaker A` and `Speaker B` differ in the last letter.
export const initialOf = (name: string) => /\s(\S)$/.exec(name)?.[1] ?? Array.from(name)[0] ?? "";

// A person or a character where a name does not fit.
export const Initial = ({ name }: { name: string }) => (
  <span aria-label={name} className="avatar" role="img" title={name}>
    {initialOf(name)}
  </span>
);

// Stands for the picture that no plugin brings yet.
export const PluginArt = ({ name, size }: { name: string; size: "small" | "card" | "large" }) => (
  <span aria-hidden className={`art ${size}`}>
    {Array.from(name)[0]}
  </span>
);

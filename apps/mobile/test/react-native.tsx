import type { ReactNode } from "react";

type Children = { children?: ReactNode };

const RENDERED_ROWS = 100;

export const AppState = { addEventListener: () => {} };
export const StyleSheet = { create: <T,>(styles: T) => styles };
export const View = ({ children }: Children) => <div>{children}</div>;
export const KeyboardAvoidingView = View;
export const ScrollView = View;
export const Text = ({ children }: Children) => <span>{children}</span>;
export const Button = ({ onPress, title }: { onPress: () => void; title: string }) => (
  <button onClick={onPress} type="button">
    {title}
  </button>
);
export const Pressable = ({ children, onPress }: Children & { onPress: () => void }) => (
  <button data-row onClick={onPress} type="button">
    {children}
  </button>
);
export const TextInput = ({ value }: { value: string }) => <input readOnly value={value} />;

export function FlatList<T>({
  data,
  renderItem,
  keyExtractor,
}: {
  data: readonly T[];
  renderItem: (info: { item: T }) => ReactNode;
  keyExtractor: (item: T) => string;
}) {
  return data
    .slice(0, RENDERED_ROWS)
    .map((item) => <div key={keyExtractor(item)}>{renderItem({ item })}</div>);
}

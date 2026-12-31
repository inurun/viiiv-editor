import { useImperativeHandle, type ReactNode, type Ref } from "react";

type Children = { children?: ReactNode };

const RENDERED_ROWS = 100;

const stateListeners: ((state: string) => void)[] = [];
export const comeBack = () => stateListeners.forEach((listener) => listener("active"));
export const AppState = {
  addEventListener: (_: string, listener: (state: string) => void) =>
    void stateListeners.push(listener),
};
const keyboardListeners = new Set<{ event: string; listener: () => void }>();
export const Keyboard = {
  addListener(event: string, listener: () => void) {
    const entry = { event, listener };
    keyboardListeners.add(entry);
    return { remove: () => void keyboardListeners.delete(entry) };
  },
};
export const moveKeyboard = (event: "keyboardDidShow" | "keyboardDidHide") =>
  keyboardListeners.forEach((entry) => entry.event === event && entry.listener());
export const Platform = { OS: "ios", isPad: false };
const linkListeners: ((event: { url: string }) => void)[] = [];
export const links = {
  opened: [] as string[],
  // As if the system had opened the app with this link.
  arrive: (url: string) => linkListeners.forEach((listener) => listener({ url })),
};
export const Linking = {
  addEventListener: (_: string, listener: (event: { url: string }) => void) =>
    void linkListeners.push(listener),
  getInitialURL: async () => null,
  openURL: async (url: string) => void links.opened.push(url),
};
type Choice = { text: string; onPress?: () => void };
export const alerts: { title: string; note: string; choices: Choice[] }[] = [];
export const Alert = {
  alert: (title: string, note: string, choices: Choice[]) =>
    void alerts.push({ title, note, choices }),
};
export const Modal = ({ visible, children }: Children & { visible: boolean }) =>
  visible && children;
export const StyleSheet = { create: <T,>(styles: T) => styles };
export const View = ({ children }: Children) => <div>{children}</div>;
export const KeyboardAvoidingView = View;
export const ScrollView = View;
export const Text = ({ children }: Children) => <span>{children}</span>;
export const Button = ({
  onPress,
  title,
  disabled,
}: {
  onPress: () => void;
  title: string;
  disabled?: boolean;
}) => (
  <button disabled={disabled} onClick={onPress} type="button">
    {title}
  </button>
);
export const ActivityIndicator = () => null;
// Only the rows of the Script can be held.
export const Pressable = ({
  children,
  onPress,
  onLongPress,
}: Children & { onPress: () => void; onLongPress?: () => void }) => (
  <button
    data-row={onLongPress && true}
    onClick={onPress}
    onContextMenu={onLongPress}
    type="button"
  >
    {children}
  </button>
);
export const Switch = ({
  value,
  onValueChange,
  accessibilityLabel,
}: {
  value: boolean;
  onValueChange: (value: boolean) => void;
  accessibilityLabel?: string;
}) => (
  <input
    aria-label={accessibilityLabel}
    checked={value}
    onChange={(event) => onValueChange(event.target.checked)}
    type="checkbox"
  />
);
export const TextInput = ({
  value,
  onChangeText,
  accessibilityLabel,
  editable = true,
  onEndEditing,
  onSubmitEditing,
  ref,
}: {
  value: string;
  onChangeText: (text: string) => void;
  accessibilityLabel?: string;
  editable?: boolean;
  onEndEditing?: () => void;
  onSubmitEditing?: () => void;
  ref?: Ref<HTMLInputElement>;
}) => (
  <input
    aria-label={accessibilityLabel}
    onChange={(event) => onChangeText(event.target.value)}
    onBlur={onEndEditing}
    onKeyDown={(event) => event.key === "Enter" && onSubmitEditing?.()}
    readOnly={!editable}
    ref={ref}
    value={value}
  />
);

export const scrolls: (number | "end")[] = [];

export function VirtualizedList<D, T>({
  data,
  getItem,
  getItemCount,
  renderItem,
  keyExtractor,
  ref,
}: {
  ref?: Ref<object>;
  data: D;
  getItem: (data: D, index: number) => T;
  getItemCount: (data: D) => number;
  renderItem: (info: { item: T }) => ReactNode;
  keyExtractor: (item: T, index: number) => string;
}) {
  useImperativeHandle(ref, () => ({
    scrollToOffset: ({ offset }: { offset: number }) => void scrolls.push(offset),
    scrollToEnd: () => void scrolls.push("end"),
  }));
  const count = Math.min(getItemCount(data), RENDERED_ROWS);
  return Array.from({ length: count }, (_, at) => {
    const item = getItem(data, at);
    return <div key={keyExtractor(item, at)}>{renderItem({ item })}</div>;
  });
}

export const FlatList = <T,>({
  data,
  ...rest
}: {
  data: readonly T[];
  renderItem: (info: { item: T }) => ReactNode;
  keyExtractor: (item: T) => string;
}) => (
  <VirtualizedList
    {...rest}
    data={data}
    getItem={(items, at) => items[at]!}
    getItemCount={(items) => items.length}
  />
);

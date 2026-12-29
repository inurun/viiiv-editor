import type { KeyboardEvent } from "react";

// WebKit reports the Enter that ends an IME composition only as keyCode 229.
export const isComposing = ({ nativeEvent, keyCode }: KeyboardEvent) =>
  nativeEvent.isComposing || keyCode === 229;

import { useEffect, useState } from "react";
import { Keyboard } from "react-native";

export function useIsTyping() {
  const [isTyping, setIsTyping] = useState(false);
  useEffect(() => {
    const listeners = [
      Keyboard.addListener("keyboardDidShow", () => setIsTyping(true)),
      Keyboard.addListener("keyboardDidHide", () => setIsTyping(false)),
    ];
    return () => listeners.forEach((listener) => listener.remove());
  }, []);
  return isTyping;
}

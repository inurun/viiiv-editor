import { useSyncExternalStore } from "react";

import { localeOf, type Language } from "./locale.ts";
import { wordsOf } from "./words.ts";

// Of this device alone. Neither the Host nor anybody else at a Script hears of it.
let chosen: Language = "system";
let preferred: readonly string[] = [];
let words = wordsOf(localeOf(chosen, preferred));
const listeners = new Set<() => void>();

function follow() {
  words = wordsOf(localeOf(chosen, preferred));
  for (const listener of listeners) listener();
}

export function subscribeLanguage(listener: () => void) {
  listeners.add(listener);
  return () => void listeners.delete(listener);
}

export const currentLanguage = () => chosen;
export const currentWords = () => words;

export function setLanguage(next: Language) {
  chosen = next;
  follow();
}

// The languages of the device, from the most to the least wanted.
export function setPreferred(next: readonly string[]) {
  preferred = next;
  follow();
}

export const useLanguage = () => useSyncExternalStore(subscribeLanguage, currentLanguage);

// Everything on the screen that uses it is written again as soon as the language changes.
export const useWords = () => useSyncExternalStore(subscribeLanguage, currentWords);

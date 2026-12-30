import { FALLBACK, type Locale } from "./locale.ts";

// What a person reads. It is the same in every language, or holds each language that its author knows,
// because people with different languages can look at it together. English is always there.
export type Text = string | { readonly [locale: string]: string };

export function textIn(locale: Locale, text: Text) {
  return typeof text === "string" ? text : (text[locale] ?? text[FALLBACK] ?? "");
}

export const englishOf = (text: Text) => textIn(FALLBACK, text);

const isTranslated = (value: unknown): value is Exclude<Text, string> =>
  typeof value === "object" && value !== null && typeof Reflect.get(value, FALLBACK) === "string";

// The text of whatever was thrown. What nobody has translated stays in the words of its author.
export function textOf(reason: unknown): Text {
  if (typeof reason === "string" || isTranslated(reason)) return reason;
  return reason instanceof Error ? reason.message : String(reason);
}

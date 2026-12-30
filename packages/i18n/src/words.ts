import { en, type Catalog } from "./en.ts";
import { ja } from "./ja.ts";
import { LOCALES, type Locale } from "./locale.ts";
import { textIn, textOf, type Text } from "./text.ts";

export const CATALOGS: Record<Locale, Catalog> = { en, ja };

function createWords(locale: Locale) {
  const day = new Intl.DateTimeFormat(locale, { month: "short", day: "numeric" });
  const dayOfYear = new Intl.DateTimeFormat(locale, { dateStyle: "medium" });
  const clock = new Intl.DateTimeFormat(locale, {
    hour: "2-digit",
    minute: "2-digit",
    hourCycle: "h23",
  });
  const catalog = CATALOGS[locale];
  return {
    ...catalog,
    locale,
    say: (text: Text) => textIn(locale, text),
    // What was thrown or refused.
    why: (reason: unknown) => textIn(locale, textOf(reason)),
    clock: (ms: number) => clock.format(ms),
    day(ms: number, now = new Date()) {
      const date = new Date(ms);
      if (date.toDateString() === now.toDateString()) return catalog.today;
      return (date.getFullYear() === now.getFullYear() ? day : dayOfYear).format(date);
    },
  };
}

// Everything that is needed to speak one language.
export type Words = ReturnType<typeof createWords>;

const words = new Map<Locale, Words>();

export function wordsOf(locale: Locale): Words {
  const made = words.get(locale) ?? createWords(locale);
  words.set(locale, made);
  return made;
}

// A text of this app in every language, for what one person may see after another or after a switch.
export const everywhere = (write: (t: Words) => string): Text =>
  Object.fromEntries(LOCALES.map((locale) => [locale, write(wordsOf(locale))]));

// How each language calls itself. Another one starts here, and the compiler asks for its catalog.
export const NAMES = { en: "English", ja: "日本語" };
export type Locale = keyof typeof NAMES;
export const LOCALES = Object.keys(NAMES) as Locale[];

// For everybody whose language is missing.
export const FALLBACK: Locale = "en";

// `system` follows the device.
export type Language = "system" | Locale;
export const LANGUAGES: readonly Language[] = ["system", ...LOCALES];

export const isLanguage = (value: unknown): value is Language =>
  LANGUAGES.some((language) => language === value);

// The first language of the person that there is, such as `ja` for `ja-JP`.
export function localeOf(language: Language, preferred: readonly string[]): Locale {
  if (language !== "system") return language;
  for (const tag of preferred) {
    const [primary] = tag.toLowerCase().split(/[-_]/);
    const found = LOCALES.find((locale) => locale === primary);
    if (found) return found;
  }
  return FALLBACK;
}

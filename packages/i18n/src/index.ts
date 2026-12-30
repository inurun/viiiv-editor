export type { Catalog } from "./en.ts";
export {
  currentLanguage,
  currentWords,
  setLanguage,
  setPreferred,
  subscribeLanguage,
  useLanguage,
  useWords,
} from "./language.ts";
export {
  FALLBACK,
  isLanguage,
  LANGUAGES,
  LOCALES,
  localeOf,
  NAMES,
  type Language,
  type Locale,
} from "./locale.ts";
export { englishOf, textIn, textOf, type Text } from "./text.ts";
export { everywhere, wordsOf, type Words } from "./words.ts";

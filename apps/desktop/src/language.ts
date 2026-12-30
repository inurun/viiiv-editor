import {
  currentWords,
  isLanguage,
  setLanguage,
  setPreferred,
  subscribeLanguage,
  type Language,
} from "@viiiv/i18n";

const KEY = "language";

function read() {
  const saved = localStorage.getItem(KEY);
  setLanguage(isLanguage(saved) ? saved : "system");
}

const follow = () => setPreferred(navigator.languages);

// All windows of this PC share what a person has chosen, whichever Project or Host they show.
export function startLanguage() {
  subscribeLanguage(() => (document.documentElement.lang = currentWords().locale));
  addEventListener("storage", ({ key }) => key === KEY && read());
  addEventListener("languagechange", follow);
  read();
  follow();
}

export function chooseLanguage(language: Language) {
  localStorage.setItem(KEY, language);
  setLanguage(language);
}

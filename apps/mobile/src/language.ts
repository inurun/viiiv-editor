import { isLanguage, setLanguage as applyLanguage, setPreferred, type Language } from "@viiiv/i18n";
import { getLocales } from "expo-localization";
import { getItem, setItem } from "expo-secure-store";
import { AppState } from "react-native";

const KEY = "language";

const follow = () => setPreferred(getLocales().map(({ languageTag }) => languageTag));

const saved = getItem(KEY);
applyLanguage(isLanguage(saved) ? saved : "system");
follow();

// The language of the system changes while the app is in the background.
AppState.addEventListener("change", (state) => {
  if (state === "active") follow();
});

export function chooseLanguage(language: Language) {
  setItem(KEY, language);
  applyLanguage(language);
}

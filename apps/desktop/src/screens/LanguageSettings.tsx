import { LANGUAGES, NAMES, useLanguage, useWords } from "@viiiv/i18n";

import { chooseLanguage } from "../language";
import { Choice } from "../ui/ToggleGroup";

export function LanguageSettings() {
  const { language: t } = useWords();
  const chosen = useLanguage();
  return (
    <section aria-label={t.title}>
      <h2>{t.title}</h2>
      <Choice
        label={t.title}
        onChange={chooseLanguage}
        options={LANGUAGES.map((value) => ({
          value,
          label: value === "system" ? t.system : NAMES[value],
        }))}
        value={chosen}
      />
      <p className="note">{t.note}</p>
    </section>
  );
}

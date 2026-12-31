import { LANGUAGES, NAMES, useLanguage, useWords } from "@viiiv/i18n";
import { useState } from "react";
import { Button, Pressable, StyleSheet, Text, View } from "react-native";

import { chooseLanguage } from "./language";
import { Sheet } from "./Sheet";

export function LanguageButton({ isHidden = false }: { isHidden?: boolean }) {
  const { language: t } = useWords();
  const chosen = useLanguage();
  const [isOpen, setIsOpen] = useState(false);
  return (
    <>
      {!isHidden && <Button onPress={() => setIsOpen(true)} title={t.title} />}
      <Sheet close={() => setIsOpen(false)} isOpen={isOpen} title={t.title}>
        <View style={styles.languages}>
          {LANGUAGES.map((language) => (
            <Pressable
              accessibilityRole="radio"
              accessibilityState={{ checked: language === chosen }}
              key={language}
              onPress={() => chooseLanguage(language)}
              style={[styles.language, language === chosen && styles.chosen]}
            >
              <Text>{language === "system" ? t.system : NAMES[language]}</Text>
            </Pressable>
          ))}
          <Text style={styles.note}>{t.note}</Text>
        </View>
      </Sheet>
    </>
  );
}

const styles = StyleSheet.create({
  languages: { padding: 16, gap: 8 },
  language: { minHeight: 44, justifyContent: "center", paddingHorizontal: 12 },
  chosen: { backgroundColor: "#dde8f4" },
  note: { fontSize: 12, color: "#666" },
});

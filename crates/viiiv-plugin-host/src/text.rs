use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::bindings::exports::viiiv::plugin::api;
use crate::error::{Error, Result};

/// The one that every text has, for everybody whose language is missing.
pub const FALLBACK: &str = "en";
const MAX_LOCALES: usize = 64;
const MAX_LOCALE_BYTES: usize = 35;

/// What a person reads, in every language that its author knows. Whoever shows it picks one, so people with
/// different languages can share what holds it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Text {
    /// The same in every language.
    Plain(String),
    /// By locale.
    Translated(BTreeMap<String, String>),
}

impl Text {
    pub fn translated<const N: usize>(locales: [&str; N], texts: [String; N]) -> Self {
        let locales = locales.into_iter().map(str::to_owned);
        Self::Translated(locales.zip(texts).collect())
    }

    /// In English if the locale is missing.
    pub fn get(&self, locale: &str) -> &str {
        match self {
            Self::Plain(text) => text,
            Self::Translated(texts) => {
                let text = texts.get(locale).or_else(|| texts.get(FALLBACK));
                text.map_or("", String::as_str)
            }
        }
    }

    /// How much it holds in all languages.
    pub fn bytes(&self) -> usize {
        self.all().map(str::len).sum()
    }

    /// The start of it in each language.
    #[must_use]
    pub fn shortened(self, max_chars: usize) -> Self {
        let shorten = |text: String| text.chars().take(max_chars).collect();
        match self {
            Self::Plain(text) => Self::Plain(shorten(text)),
            Self::Translated(texts) => {
                let texts = texts.into_iter();
                Self::Translated(
                    texts
                        .map(|(locale, text)| (locale, shorten(text)))
                        .collect(),
                )
            }
        }
    }

    /// Whether a person sees all of it in any language, and something at all.
    pub(crate) fn is_shown(&self, max_chars: usize) -> bool {
        self.is_complete()
            && self
                .all()
                .all(|text| !text.trim().is_empty() && is_shown(text, max_chars))
    }

    fn is_complete(&self) -> bool {
        match self {
            Self::Plain(_) => true,
            Self::Translated(texts) => {
                texts.contains_key(FALLBACK)
                    && texts.len() <= MAX_LOCALES
                    && texts.keys().all(|locale| is_locale(locale))
            }
        }
    }

    fn all(&self) -> impl Iterator<Item = &str> {
        let (plain, translated) = match self {
            Self::Plain(text) => (Some(text), None),
            Self::Translated(texts) => (None, Some(texts.values())),
        };
        let translated = translated.into_iter().flatten();
        plain.into_iter().chain(translated).map(String::as_str)
    }
}

fn is_locale(locale: &str) -> bool {
    let is_part = |part: &str| {
        (1..=8).contains(&part.len()) && part.bytes().all(|byte| byte.is_ascii_alphanumeric())
    };
    locale.len() <= MAX_LOCALE_BYTES && locale.split('-').all(is_part)
}

/// In English, for logs and for whoever knows no language.
impl fmt::Display for Text {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.get(FALLBACK))
    }
}

impl std::error::Error for Text {}

impl TryFrom<api::Text> for Text {
    type Error = Error;

    fn try_from(text: api::Text) -> Result<Self> {
        let translations = match text {
            api::Text::Plain(text) => return Ok(Self::Plain(text)),
            api::Text::Translated(translations) => translations,
        };
        let count = translations.len();
        let texts = translations.into_iter().map(|it| (it.locale, it.text));
        let texts: BTreeMap<_, _> = texts.collect();
        let is_unique = texts.len() == count;
        let text = Self::Translated(texts);
        if is_unique && text.is_complete() {
            return Ok(text);
        }
        let reason = "the locales of a text".to_owned();
        Err(Error::InvalidRequest(reason))
    }
}

impl From<Text> for api::Text {
    fn from(text: Text) -> Self {
        match text {
            Text::Plain(text) => Self::Plain(text),
            Text::Translated(texts) => {
                let texts = texts.into_iter();
                let texts = texts.map(|(locale, text)| api::Translation { locale, text });
                Self::Translated(texts.collect())
            }
        }
    }
}

/// Functions that return a `Text`. The array types make sure that each has all locales of the first line.
#[macro_export]
macro_rules! texts {
    (
        [$($locale:literal),+];
        $($(#[$meta:meta])* $vis:vis fn $name:ident($($arg:ident: $type:ty),*) = [$($text:expr),+ $(,)?];)+
    ) => {
        const LOCALES: [&str; [$($locale),+].len()] = [$($locale),+];
        $(
            $(#[$meta])*
            $vis fn $name($($arg: $type),*) -> $crate::Text {
                $crate::Text::translated(LOCALES, [$(::std::string::String::from($text)),+])
            }
        )+
    };
}

/// The Unicode category `Cf` and the property `Default_Ignorable_Code_Point`, which are invisible or
/// change the order of others, and the blank Braille pattern.
const HIDDEN: [(char, char); 26] = [
    ('\u{ad}', '\u{ad}'),
    ('\u{34f}', '\u{34f}'),
    ('\u{600}', '\u{605}'),
    ('\u{61c}', '\u{61c}'),
    ('\u{6dd}', '\u{6dd}'),
    ('\u{70f}', '\u{70f}'),
    ('\u{890}', '\u{891}'),
    ('\u{8e2}', '\u{8e2}'),
    ('\u{115f}', '\u{1160}'),
    ('\u{17b4}', '\u{17b5}'),
    ('\u{180b}', '\u{180f}'),
    ('\u{200b}', '\u{200f}'),
    ('\u{202a}', '\u{202e}'),
    ('\u{2060}', '\u{206f}'),
    ('\u{2800}', '\u{2800}'),
    ('\u{3164}', '\u{3164}'),
    ('\u{fe00}', '\u{fe0f}'),
    ('\u{feff}', '\u{feff}'),
    ('\u{ffa0}', '\u{ffa0}'),
    ('\u{fff0}', '\u{fffb}'),
    ('\u{110bd}', '\u{110bd}'),
    ('\u{110cd}', '\u{110cd}'),
    ('\u{13430}', '\u{1343f}'),
    ('\u{1bca0}', '\u{1bca3}'),
    ('\u{1d173}', '\u{1d17a}'),
    ('\u{e0000}', '\u{e0fff}'),
];

/// Whether a person who decides about the text sees all of it, as it is.
pub fn is_shown(text: &str, max_chars: usize) -> bool {
    let is_line_break = |c: char| matches!(c, '\u{2028}' | '\u{2029}');
    let is_in_table = |c: char| {
        let mut ranges = HIDDEN.iter();
        ranges.any(|(first, last)| (*first..=*last).contains(&c))
    };
    let is_hidden = |c: char| c.is_control() || is_line_break(c) || is_in_table(c);
    text.chars().count() <= max_chars && !text.contains(is_hidden)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn characters_that_nobody_sees_are_found() {
        for c in "\u{34f}\u{115f}\u{1160}\u{202e}\u{2800}\u{3164}\u{fe0f}\u{ffa0}\u{e0100}".chars()
        {
            assert!(!is_shown(&format!("a{c}b"), 9), "{c:?}");
        }
        assert!(is_shown("한글 ｶﾞ　が🎤", 9));
    }

    #[test]
    fn a_missing_language_falls_back_to_english() {
        let text = Text::translated(["en", "ja"], ["Row 3".into(), "3 行目".into()]);
        assert_eq!(text.get("ja"), "3 行目");
        assert_eq!(text.get("fr"), "Row 3");
        assert_eq!(text.to_string(), "Row 3");
        assert_eq!(Text::Plain("ずんだもん".into()).get("en"), "ずんだもん");
        assert_eq!(
            serde_json::to_string(&text).unwrap(),
            r#"{"en":"Row 3","ja":"3 行目"}"#
        );
    }

    #[test]
    fn a_text_of_a_plugin_has_english_and_each_locale_once() {
        let read = |locales: &[&str]| {
            let texts = locales.iter().map(|locale| api::Translation {
                locale: (*locale).to_owned(),
                text: "a".to_owned(),
            });
            Text::try_from(api::Text::Translated(texts.collect()))
        };
        assert!(read(&["en"]).is_ok());
        assert!(read(&["ja", "pt-BR", "en"]).is_ok());
        for broken in [&[][..], &["ja"], &["en", "en"], &["en", ""], &["en", "j a"]] {
            assert!(read(broken).is_err(), "{broken:?}");
        }
    }

    #[test]
    fn a_limit_holds_for_every_language() {
        let is_shown =
            |ja: &str| Text::translated(["en", "ja"], ["ok".into(), ja.into()]).is_shown(3);
        assert!(is_shown("三文字"));
        for hidden in ["四文字だ", " ", "a\u{202e}"] {
            assert!(!is_shown(hidden), "{hidden:?}");
        }
    }
}

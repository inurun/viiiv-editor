use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::{Text, Translation};

/// The language of whoever knows no other.
const FALLBACK: &str = "en";

impl Text {
    /// The same in every language, such as a name.
    pub fn plain(text: impl Into<String>) -> Self {
        Self::Plain(text.into())
    }

    pub fn translated<const N: usize>(locales: [&str; N], texts: [String; N]) -> Self {
        let texts = locales.into_iter().zip(texts);
        let texts = texts.map(|(locale, text)| Translation {
            locale: locale.into(),
            text,
        });
        Self::Translated(texts.collect())
    }

    /// In English if the locale is missing.
    pub fn get(&self, locale: &str) -> &str {
        match self {
            Self::Plain(text) => text,
            Self::Translated(texts) => {
                let find = |locale| texts.iter().find(|text| text.locale == locale);
                let found = find(locale).or_else(|| find(FALLBACK));
                found.map_or("", |found| &found.text)
            }
        }
    }
}

/// How a text is kept in `ext` and `data`: a string, or an object from locales to strings.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum Stored {
    Plain(String),
    Translated(BTreeMap<String, String>),
}

impl Serialize for Text {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let stored = match self {
            Self::Plain(text) => Stored::Plain(text.clone()),
            Self::Translated(texts) => {
                let texts = texts.iter();
                let texts = texts.map(|it| (it.locale.clone(), it.text.clone()));
                Stored::Translated(texts.collect())
            }
        };
        stored.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Text {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(match Stored::deserialize(deserializer)? {
            Stored::Plain(text) => Self::Plain(text),
            Stored::Translated(texts) => {
                let texts = texts.into_iter();
                let texts = texts.map(|(locale, text)| Translation { locale, text });
                Self::Translated(texts.collect())
            }
        })
    }
}

/// Functions that return a `Text`. The array types make sure that each has all locales of the first line.
///
/// ```ignore
/// viiiv_plugin::texts! {
///     ["en", "ja"];
///
///     pub(crate) fn export() = ["Export", "書き出す"];
///     pub(crate) fn lines(count: u64) = [format!("{count} lines"), format!("{count} 行")];
/// }
/// ```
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

crate::texts! {
    ["en", "ja"];

    pub fn of_speaker() = ["The voice of the speaker", "話者に設定した声"];
    pub fn unknown_action(name: &str) = [
        format!("unknown action: {name}"),
        format!("不明な操作です：{name}"),
    ];
    pub fn unknown_input(name: &str) = [
        format!("unknown input: {name}"),
        format!("不明な入力です：{name}"),
    ];
}

/// For an error of a parser, whose own words are only English.
pub fn unreadable(error: impl fmt::Display) -> Text {
    let japanese = format!("データを処理できません（{error}）");
    Text::translated(LOCALES, [error.to_string(), japanese])
}

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

/// In the order in which they are written. `Mod` is Command on macOS and Ctrl elsewhere, and `Ctrl` is the Control key of macOS.
const MODIFIERS: [&str; 4] = ["Mod", "Ctrl", "Alt", "Shift"];
const NAMED: [&str; 16] = [
    "ArrowDown",
    "ArrowLeft",
    "ArrowRight",
    "ArrowUp",
    "Backspace",
    "Delete",
    "End",
    "Enter",
    "Escape",
    "Home",
    "Insert",
    "PageDown",
    "PageUp",
    "Plus",
    "Space",
    "Tab",
];
const FUNCTION_KEYS: u8 = 12;

/// A key with its modifiers, such as `Mod+Shift+Z`. The same keys are always the same text.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Keys(String);

impl Keys {
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether they mean the same on every PC and never type anything.
    pub(crate) fn is_portable(&self) -> bool {
        let (modifiers, key) = split(&self.0);
        !modifiers.contains("Ctrl") && (modifiers.contains("Mod") || is_function_key(key))
    }
}

impl TryFrom<String> for Keys {
    type Error = Error;

    fn try_from(text: String) -> Result<Self> {
        let (modifiers, key) = split(&text);
        let used = MODIFIERS.iter().filter(|name| modifiers.contains(*name));
        let written: String = used.map(|name| format!("{name}+")).collect();
        if is_key(key) && format!("{written}{key}") == text {
            return Ok(Self(text));
        }
        Err(Error::InvalidRequest(format!("keys {text:?}")))
    }
}

impl From<Keys> for String {
    fn from(keys: Keys) -> Self {
        keys.0
    }
}

fn split(text: &str) -> (BTreeSet<&str>, &str) {
    let mut parts: Vec<_> = text.split('+').collect();
    let key = parts.pop().unwrap_or_default();
    (parts.into_iter().collect(), key)
}

fn is_key(key: &str) -> bool {
    let is_printable = |c: char| c.is_ascii_graphic() && !c.is_ascii_lowercase() && c != '+';
    let mut chars = key.chars();
    let is_single = chars.next().is_some_and(is_printable) && chars.next().is_none();
    is_single || NAMED.contains(&key) || is_function_key(key)
}

fn is_function_key(key: &str) -> bool {
    (1..=FUNCTION_KEYS).any(|number| key == format!("F{number}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(text: &str) -> Result<Keys> {
        Keys::try_from(text.to_owned())
    }

    #[test]
    fn the_same_keys_have_only_one_text() {
        for text in [
            "Mod+Z",
            "Mod+Ctrl+Alt+Shift+Z",
            "Alt+ArrowUp",
            "Mod+,",
            "Mod+Plus",
            "Backspace",
            "F12",
            "1",
        ] {
            assert_eq!(keys(text).unwrap().as_str(), text);
        }
        for text in [
            "",
            "Mod",
            "Mod+",
            "+",
            "Mod++",
            "mod+Z",
            "Mod+z",
            "Shift+Mod+Z",
            "Mod+Mod+Z",
            "Cmd+Z",
            "Mod+ZZ",
            "Mod+あ",
            "Mod+ ",
            "F0",
            "F13",
            "Mod+Z\n",
        ] {
            assert!(keys(text).is_err(), "{text:?}");
        }
    }

    #[test]
    fn portable_keys_type_nothing_on_any_pc() {
        for (text, is_portable) in [
            ("Mod+Shift+S", true),
            ("F5", true),
            ("Shift+F5", true),
            ("S", false),
            ("Shift+S", false),
            ("Alt+S", false),
            ("Ctrl+S", false),
            ("Mod+Ctrl+S", false),
            ("Enter", false),
        ] {
            assert_eq!(keys(text).unwrap().is_portable(), is_portable, "{text}");
        }
    }
}

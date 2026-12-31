use serde::{Deserialize, Serialize};
use viiiv_plugin::Text;

use crate::voice::VoiceKey;

const JAPANESE: &str = "ja_JP";
const ENGLISH: &str = "en_US";

/// A voice library of the app, as it is kept in the plugin data.
#[derive(Serialize, Deserialize)]
pub(crate) struct Library {
    pub(crate) name: String,
    pub(crate) version: String,
    pub(crate) label: Text,
    language: String,
    /// Asked for one by one, because the list does not have them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) styles: Option<Styles>,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Styles {
    pub(crate) names: Vec<String>,
    /// The weights that the library has by itself.
    pub(crate) usual: Vec<f64>,
}

#[derive(Deserialize)]
struct Listed {
    items: Vec<Item>,
}

#[derive(Deserialize)]
struct Item {
    voice_name: String,
    voice_version: String,
    #[serde(default)]
    display_names: Vec<DisplayName>,
    languages: Vec<String>,
}

#[derive(Deserialize)]
struct DisplayName {
    language: String,
    name: String,
}

#[derive(Deserialize)]
struct Details {
    voice_name: String,
    voice_version: String,
    #[serde(default)]
    style_names: Vec<String>,
    #[serde(default)]
    default_style_weights: Vec<f64>,
}

impl Library {
    pub(crate) fn parse(data: &str) -> Option<Vec<Self>> {
        serde_json::from_str(data).ok()
    }

    pub(crate) fn key(&self) -> VoiceKey {
        VoiceKey::new(&self.language, &self.name)
    }
}

impl From<Item> for Library {
    fn from(item: Item) -> Self {
        let named = |language| {
            let mut names = item.display_names.iter();
            let found = names.find(|it| it.language == language);
            found.map(|it| it.name.clone())
        };
        let label = match (named(ENGLISH), named(JAPANESE)) {
            (Some(english), Some(japanese)) => Text::translated(["en", "ja"], [english, japanese]),
            (Some(name), None) | (None, Some(name)) => Text::Plain(name),
            (None, None) => Text::plain(&item.voice_name),
        };
        let mut languages = item.languages.iter();
        let language = languages.find(|it| *it == JAPANESE);
        let language = language.or(item.languages.first()).cloned();
        Self {
            language: language.unwrap_or_else(|| JAPANESE.into()),
            name: item.voice_name,
            version: item.voice_version,
            label,
            styles: None,
        }
    }
}

/// The answer to `GET /voices`. Of several versions the app uses the last.
pub(crate) fn list(answer: &str, known: Vec<Library>) -> Option<Vec<Library>> {
    let Listed { items } = serde_json::from_str(answer).ok()?;
    let mut libraries: Vec<Library> = Vec::new();
    for mut library in items.into_iter().map(Library::from) {
        let same =
            |other: &&Library| (&other.name, &other.version) == (&library.name, &library.version);
        library.styles = known.iter().find(same).and_then(|it| it.styles.clone());
        match libraries.iter_mut().find(|it| it.name == library.name) {
            Some(older) => *older = library,
            None => libraries.push(library),
        }
    }
    Some(libraries)
}

/// The answer to `GET /voices/{voice_name}/{voice_version}`.
pub(crate) fn detail(answer: &str, libraries: &mut [Library]) -> Option<()> {
    let details: Details = serde_json::from_str(answer).ok()?;
    let mut usual = details.default_style_weights;
    usual.resize(details.style_names.len(), 0.0);
    let is_meant =
        |it: &&mut Library| it.name == details.voice_name && it.version == details.voice_version;
    // It may be gone from the list meanwhile.
    if let Some(library) = libraries.iter_mut().find(is_meant) {
        library.styles = Some(Styles {
            names: details.style_names,
            usual,
        });
    }
    Some(())
}

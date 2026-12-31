use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use viiiv_plugin::{Dial, DialValues, Ext, Row, SpeakerVoice, ext_of, speaker_voice};

use crate::texts;

pub(crate) const ID: &str = "viiiv.aivoice2";
pub(crate) const NAMESPACE: &str = "aivoice2";
/// Longer ones could take the helper more than its time.
pub(crate) const MAX_CHARS: usize = 1_000;
pub(crate) const MAX_STYLE: f64 = 1.0;
const HASH_BYTES: usize = 16;

/// Their ranges are those of the manual of the app.
pub(crate) const DIALS: [Dial; 4] = [
    dial("volume", texts::volume, 0.0, 2.0),
    dial("speed", texts::speed, 0.5, 4.0),
    dial("pitch", texts::pitch, 0.5, 2.0),
    dial("range", texts::range, 0.0, 2.0),
];

const fn dial(
    slot: &'static str,
    label: fn(f64) -> viiiv_plugin::Text,
    min: f64,
    max: f64,
) -> Dial {
    Dial {
        slot,
        label,
        min,
        max,
        usual: 1.0,
    }
}

/// The ext of the script.
#[derive(Default, Serialize, Deserialize)]
pub(crate) struct Setup {
    #[serde(default, skip_serializing_if = "DialValues::is_empty")]
    pub(crate) dials: DialValues,
    /// By character and then by style.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) styles: BTreeMap<String, DialValues>,
}

impl Setup {
    pub(crate) fn of(settings: &[Ext]) -> Self {
        let ext = ext_of(settings, NAMESPACE);
        ext.and_then(|ext| serde_json::from_str(ext).ok())
            .unwrap_or_default()
    }

    pub(crate) fn style(&self, character: &str, style: &str) -> f64 {
        let levels = self.styles.get(character);
        levels
            .and_then(|levels| levels.get(style))
            .map_or(0.0, |level| fit(*level))
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.dials.is_empty() && self.styles.is_empty()
    }
}

/// The ext of one row.
#[derive(Default, Serialize, Deserialize)]
pub(crate) struct Line {
    /// Only if the line has another character than its speaker.
    #[serde(default, rename = "voice", skip_serializing_if = "Option::is_none")]
    pub(crate) own: Option<String>,
    #[serde(default, skip_serializing_if = "DialValues::is_empty")]
    pub(crate) dials: DialValues,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    styles: Option<OwnStyles>,
}

#[derive(Serialize, Deserialize)]
struct OwnStyles {
    /// Another character has other styles.
    voice: String,
    levels: DialValues,
}

impl Line {
    pub(crate) fn of(row: &Row) -> Self {
        let ext = ext_of(&row.ext, NAMESPACE);
        ext.and_then(|ext| serde_json::from_str(ext).ok())
            .unwrap_or_default()
    }
}

/// A line with everything that it is spoken with.
pub(crate) struct Voice {
    pub(crate) character: String,
    pub(crate) of_speaker: Option<String>,
    pub(crate) line: Line,
    pub(crate) setup: Setup,
    text: String,
}

/// The app shows two digits.
pub(crate) fn round(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

pub(crate) fn fit(level: f64) -> f64 {
    if level.is_finite() {
        round(level).clamp(0.0, MAX_STYLE)
    } else {
        0.0
    }
}

/// The Host passes on no control characters.
fn sayable(text: &str) -> String {
    let text = text.replace("\r\n", " ");
    text.replace(char::is_control, " ").trim().to_owned()
}

impl Voice {
    /// Nothing if nobody has given the line a character of this app.
    pub(crate) fn of(row: &Row, settings: &[Ext]) -> Option<Self> {
        let line = Line::of(row);
        let of_speaker = match speaker_voice(row, settings, ID) {
            SpeakerVoice::Unset => None,
            SpeakerVoice::Here(character) => Some(character),
            SpeakerVoice::Elsewhere => return None,
        };
        Some(Self {
            character: line.own.clone().or_else(|| of_speaker.clone())?,
            of_speaker,
            line,
            setup: Setup::of(settings),
            text: sayable(&row.text),
        })
    }

    pub(crate) fn is_too_long(&self) -> bool {
        self.text.chars().count() > MAX_CHARS
    }

    pub(crate) fn levels(&self) -> [&DialValues; 2] {
        [&self.line.dials, &self.setup.dials]
    }

    /// Nothing while the line follows the script in all of them.
    pub(crate) fn own_styles(&self) -> Option<&DialValues> {
        let own = self.line.styles.as_ref();
        let own = own.filter(|own| own.voice == self.character);
        own.map(|own| &own.levels).filter(|it| !it.is_empty())
    }

    pub(crate) fn style(&self, name: &str) -> f64 {
        let own = self.own_styles().and_then(|own| own.get(name));
        own.map_or_else(|| self.inherited_style(name), |level| fit(*level))
    }

    pub(crate) fn inherited_style(&self, name: &str) -> f64 {
        self.setup.style(&self.character, name)
    }

    pub(crate) fn set_styles(&mut self, levels: DialValues) {
        let voice = self.character.clone();
        self.line.styles = Some(OwnStyles { voice, levels }).filter(|it| !it.levels.is_empty());
    }

    /// Those that somebody has set, also to 0, since the character may have them set in the app.
    pub(crate) fn styles(&self) -> BTreeMap<&str, f64> {
        let of_script = self.setup.styles.get(&self.character);
        let names = of_script
            .into_iter()
            .chain(self.own_styles())
            .flat_map(BTreeMap::keys);
        names.map(|name| (&**name, self.style(name))).collect()
    }

    /// What the sound depends on. An empty value leaves it to the app.
    pub(crate) fn values(&self) -> [String; 7] {
        let levels = self.levels();
        let set = |dial: &Dial| {
            let is_set = levels.iter().any(|it| it.contains_key(dial.slot));
            let value = is_set.then(|| round(dial.value(&levels)).to_string());
            value.unwrap_or_default()
        };
        let [volume, speed, pitch, range] = DIALS.each_ref().map(set);
        let styles = self.styles();
        let styles = if styles.is_empty() {
            String::new()
        } else {
            serde_json::json!(styles).to_string()
        };
        let (text, character) = (self.text.clone(), self.character.clone());
        [text, character, volume, speed, pitch, range, styles]
    }

    /// Named after everything that the sound depends on.
    pub(crate) fn artifact(&self) -> String {
        // No value has a control character, so none can look like two.
        let hash = Sha256::digest(self.values().join("\n"));
        let hash = hash.iter().take(HASH_BYTES);
        let name: String = hash.map(|byte| format!("{byte:02x}")).collect();
        format!("{name}.wav")
    }
}

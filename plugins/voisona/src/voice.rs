use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use viiiv_plugin::{Dial, DialValues, Ext, Row, SpeakerVoice, Text, ext_of, speaker_voice};

use crate::texts;
use crate::tsml::Accents;

pub(crate) const ID: &str = "viiiv.voisona";
pub(crate) const NAMESPACE: &str = "voisona";
/// What the app takes at once.
pub(crate) const MAX_CHARS: usize = 500;
const HASH_BYTES: usize = 16;

/// Named like the parameters of the app.
pub(crate) const DIALS: [Dial; 6] = [
    dial("speed", texts::speed, 0.2, 5.0, 1.0),
    dial("pitch", texts::pitch, -600.0, 600.0, 0.0),
    dial("intonation", texts::intonation, 0.0, 2.0, 1.0),
    dial("volume", texts::volume, -8.0, 8.0, 0.0),
    dial("alp", texts::alp, -1.0, 1.0, 0.0),
    dial("huskiness", texts::huskiness, -20.0, 20.0, 0.0),
];

const fn dial(slot: &'static str, label: fn(f64) -> Text, min: f64, max: f64, usual: f64) -> Dial {
    Dial {
        slot,
        label,
        min,
        max,
        usual,
    }
}

/// A voice library and the language that it speaks, as `<language>:<name>`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub(crate) struct VoiceKey {
    pub(crate) language: String,
    pub(crate) name: String,
}

impl VoiceKey {
    pub(crate) fn new(language: &str, name: &str) -> Self {
        Self {
            language: language.into(),
            name: name.into(),
        }
    }

    pub(crate) fn parse(text: &str) -> Option<Self> {
        let (language, name) = text.split_once(':')?;
        (!language.is_empty() && !name.is_empty()).then(|| Self::new(language, name))
    }
}

impl fmt::Display for VoiceKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.language, self.name)
    }
}

impl From<VoiceKey> for String {
    fn from(key: VoiceKey) -> Self {
        key.to_string()
    }
}

impl TryFrom<String> for VoiceKey {
    type Error = &'static str;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        Self::parse(&text).ok_or("not a voice")
    }
}

/// The ext of the script.
#[derive(Default, Serialize, Deserialize)]
pub(crate) struct Setup {
    #[serde(default, skip_serializing_if = "DialValues::is_empty")]
    pub(crate) dials: DialValues,
    /// The weights of the styles of each voice.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) styles: BTreeMap<VoiceKey, Vec<f64>>,
}

impl Setup {
    pub(crate) fn of(settings: &[Ext]) -> Self {
        let ext = ext_of(settings, NAMESPACE);
        ext.and_then(|ext| serde_json::from_str(ext).ok())
            .unwrap_or_default()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.dials.is_empty() && self.styles.is_empty()
    }
}

/// The ext of one row.
#[derive(Default, Serialize, Deserialize)]
pub(crate) struct Line {
    /// Only if the line has another voice than its speaker.
    #[serde(default, rename = "voice", skip_serializing_if = "Option::is_none")]
    pub(crate) own: Option<VoiceKey>,
    #[serde(default, skip_serializing_if = "DialValues::is_empty")]
    pub(crate) dials: DialValues,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) styles: Option<OwnStyles>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reading: Option<Reading>,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct OwnStyles {
    /// Another voice has other styles.
    pub(crate) voice: VoiceKey,
    pub(crate) weights: Vec<f64>,
}

/// How the app reads `text`, with the accents that a person changed.
#[derive(Serialize, Deserialize)]
struct Reading {
    text: String,
    language: String,
    tsml: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    highs: Option<Vec<bool>>,
}

/// A line with everything that it is spoken with.
pub(crate) struct Voice {
    pub(crate) key: VoiceKey,
    pub(crate) of_speaker: Option<VoiceKey>,
    pub(crate) line: Line,
    pub(crate) setup: Setup,
    text: String,
}

impl Line {
    pub(crate) fn of(row: &Row) -> Self {
        let ext = ext_of(&row.ext, NAMESPACE);
        ext.and_then(|ext| serde_json::from_str(ext).ok())
            .unwrap_or_default()
    }
}

/// `<` begins a tag for the app, and a text with one fails.
pub(crate) fn sayable(text: &str) -> String {
    text.replace('<', "＜")
}

impl Voice {
    /// Nothing if nobody has given the line a voice of this app.
    pub(crate) fn of(row: &Row, settings: &[Ext]) -> Option<Self> {
        let line = Line::of(row);
        let of_speaker = match speaker_voice(row, settings, ID) {
            SpeakerVoice::Unset => None,
            SpeakerVoice::Here(key) => VoiceKey::parse(&key),
            SpeakerVoice::Elsewhere => return None,
        };
        Some(Self {
            key: line.own.clone().or_else(|| of_speaker.clone())?,
            of_speaker,
            line,
            setup: Setup::of(settings),
            text: row.text.clone(),
        })
    }

    pub(crate) fn levels(&self) -> [&DialValues; 2] {
        [&self.line.dials, &self.setup.dials]
    }

    /// Nothing while the line follows the script.
    pub(crate) fn own_weights(&self) -> Option<&Vec<f64>> {
        let styles = self.line.styles.as_ref();
        let weights = styles.filter(|styles| styles.voice == self.key);
        weights
            .map(|styles| &styles.weights)
            .filter(|it| are_heard(it))
    }

    /// Nothing while the voice has those that it has by itself.
    pub(crate) fn inherited_weights(&self) -> Option<&Vec<f64>> {
        let weights = self.setup.styles.get(&self.key);
        weights.filter(|weights| are_heard(weights))
    }

    pub(crate) fn set_weights(&mut self, weights: Option<Vec<f64>>) {
        let voice = self.key.clone();
        self.line.styles = weights.map(|weights| OwnStyles { voice, weights });
    }

    /// Accents that a person changed stay if the moras are the same.
    pub(crate) fn read(&mut self, tsml: &str) {
        let labels = |tsml: &str| Accents::of(tsml).map(|accents| accents.labels);
        let old = self.line.reading.take();
        let old = old.filter(|old| labels(&old.tsml) == labels(tsml));
        self.line.reading = Some(Reading {
            text: self.text.clone(),
            language: self.key.language.clone(),
            tsml: tsml.into(),
            highs: old.and_then(|old| old.highs),
        });
    }

    fn reading(&self) -> Option<&Reading> {
        let is_current = |it: &&Reading| it.text == self.text && it.language == self.key.language;
        self.line.reading.as_ref().filter(is_current)
    }

    pub(crate) fn has_reading(&self) -> bool {
        self.reading().is_some()
    }

    pub(crate) fn is_outdated(&self) -> bool {
        self.line.reading.is_some() && !self.has_reading()
    }

    /// The accents now and those of the app. Nothing if they cannot be changed.
    pub(crate) fn accents(&self) -> Option<(Accents, Vec<bool>)> {
        let reading = self.reading()?;
        let mut accents = Accents::of(&reading.tsml)?;
        let original = accents.highs.clone();
        if let Some(highs) = &reading.highs
            && highs.len() == original.len()
        {
            accents.highs.clone_from(highs);
        }
        Some((accents, original))
    }

    /// `values` are those of the first moras. Nothing if there is no reading for them.
    pub(crate) fn edit(&mut self, values: &[f64]) -> Option<()> {
        let (mut accents, original) = self.accents()?;
        for (high, value) in accents.highs.iter_mut().zip(values) {
            *high = *value >= 0.5;
        }
        let is_edited = accents.highs != original;
        self.line.reading.as_mut()?.highs = is_edited.then_some(accents.highs);
        Some(())
    }

    pub(crate) fn reset(&mut self) {
        if let Some(reading) = &mut self.line.reading {
            reading.highs = None;
        }
    }

    /// The analyzed text with the accents of a person. The app reads the text in the same way by itself.
    fn edited(&self) -> Option<String> {
        let (accents, original) = self.accents()?;
        let reading = self.reading().filter(|_| accents.highs != original)?;
        Some(accents.write(&reading.tsml))
    }

    pub(crate) fn is_edited(&self) -> bool {
        self.edited().is_some()
    }

    /// The body of `POST /speech-syntheses`.
    pub(crate) fn body(&self) -> String {
        let mut parameters: serde_json::Map<_, _> = DIALS
            .iter()
            .map(|dial| (dial.slot.to_owned(), json!(dial.value(&self.levels()))))
            .collect();
        if let Some(weights) = self.own_weights().or(self.inherited_weights()) {
            let weights = weights.iter().map(|weight| fit(*weight));
            parameters.insert("style_weights".into(), weights.collect());
        }
        let mut body = json!({
            "language": self.key.language,
            "voice_name": self.key.name,
            "text": sayable(&self.text),
            "destination": "memory",
            // Only a finished request makes room, and nobody else would remove one.
            "force_enqueue": true,
            "global_parameters": parameters,
        });
        if let Some(analyzed) = self.edited() {
            body["text"] = "".into();
            body["analyzed_text"] = analyzed.into();
        }
        body.to_string()
    }

    /// Named after everything that the sound depends on.
    pub(crate) fn artifact(&self) -> String {
        let hash = Sha256::digest(self.body());
        let hash = hash.iter().take(HASH_BYTES);
        let name: String = hash.map(|byte| format!("{byte:02x}")).collect();
        format!("{name}.wav")
    }
}

fn fit(weight: f64) -> f64 {
    if weight.is_finite() {
        (weight.clamp(0.0, 1.0) * 100.0).round() / 100.0
    } else {
        0.0
    }
}

/// The app wants at least one style.
pub(crate) fn are_heard(weights: &[f64]) -> bool {
    weights.iter().any(|weight| fit(*weight) > 0.0)
}

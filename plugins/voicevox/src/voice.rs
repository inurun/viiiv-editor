use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use viiiv_plugin::Row;

pub(crate) const NAMESPACE: &str = "voicevox";
/// Natural logarithms of the frequency, the range of the VOICEVOX editor.
pub(crate) const MIN_PITCH: f64 = 3.0;
pub(crate) const MAX_PITCH: f64 = 6.5;
const SAME_PITCH: f64 = 1e-9;
const HASH_BYTES: usize = 16;

/// The ext of one row.
#[derive(Serialize, Deserialize)]
pub(crate) struct Voice {
    pub(crate) style: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reading: Option<Reading>,
}

/// What the engine made of `text`, with the pitches that a person changed.
#[derive(Serialize, Deserialize)]
pub(crate) struct Reading {
    text: String,
    style: u32,
    query: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pitch: Option<Vec<f64>>,
}

impl Voice {
    pub(crate) fn of(row: &Row) -> Option<Self> {
        let ext = row.ext.iter().find(|ext| ext.namespace == NAMESPACE)?;
        serde_json::from_str(&ext.value).ok()
    }

    /// Keeps the reading of the previous voice, which is out of date until the engine answers.
    pub(crate) fn assign(row: &Row, style: u32) -> Self {
        let reading = Self::of(row).and_then(|voice| voice.reading);
        Self { style, reading }
    }

    /// The reading, if it still belongs to the text and the style.
    pub(crate) fn current(self, text: &str) -> Option<Reading> {
        let is_current = |reading: &Reading| reading.text == text && reading.style == self.style;
        self.reading.filter(is_current)
    }

    pub(crate) fn is_outdated(&self, text: &str) -> bool {
        let is_outdated = |reading: &Reading| reading.text != text || reading.style != self.style;
        self.reading.as_ref().is_some_and(is_outdated)
    }

    /// Pitches that a person changed stay if the engine reads the same moras in the same voice.
    pub(crate) fn read(self, text: String, query: Value) -> Self {
        let mut reading = Reading {
            text,
            style: self.style,
            query,
            pitch: None,
        };
        if let Some(old) = self.reading
            && old.style == reading.style
            && old.labels() == reading.labels()
        {
            reading.pitch = old.pitch;
        }
        Self {
            style: self.style,
            reading: Some(reading),
        }
    }
}

impl From<Reading> for Voice {
    fn from(reading: Reading) -> Self {
        Self {
            style: reading.style,
            reading: Some(reading),
        }
    }
}

impl Reading {
    pub(crate) fn style(&self) -> u32 {
        self.style
    }

    pub(crate) fn labels(&self) -> Vec<String> {
        let text = |mora: &Value| mora["text"].as_str().unwrap_or_default().to_owned();
        moras(&self.query).map(text).collect()
    }

    /// As the engine read them, for display.
    pub(crate) fn original(&self) -> Vec<f64> {
        engine_pitches(&self.query).map(shown).collect()
    }

    pub(crate) fn pitches(&self) -> Vec<f64> {
        self.applied().into_iter().map(shown).collect()
    }

    pub(crate) fn is_edited(&self) -> bool {
        self.pitch.is_some()
    }

    pub(crate) fn reset(&mut self) {
        self.pitch = None;
    }

    /// `values` are the shown pitches of the first moras.
    pub(crate) fn edit(&mut self, values: &[f64]) {
        let mut pitches = self.applied();
        for (pitch, value) in pitches.iter_mut().zip(values) {
            let is_changed = (shown(*pitch) - value).abs() > SAME_PITCH;
            if is_voiced(*pitch) && is_changed && value.is_finite() {
                *pitch = value.clamp(MIN_PITCH, MAX_PITCH);
            }
        }
        let mut both = pitches.iter().zip(engine_pitches(&self.query));
        let is_edited = both.any(|(pitch, original)| (pitch - original).abs() > SAME_PITCH);
        self.pitch = is_edited.then_some(pitches);
    }

    /// The body of `POST /synthesis`.
    pub(crate) fn query(&self) -> String {
        let mut query = self.query.clone();
        let phrases = query.get_mut("accent_phrases");
        let moras = phrases
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
            .filter_map(|phrase| phrase.get_mut("moras")?.as_array_mut())
            .flatten()
            .filter_map(Value::as_object_mut);
        for (mora, pitch) in moras.zip(self.applied()) {
            mora.insert("pitch".to_owned(), pitch.into());
        }
        query.to_string()
    }

    /// Named after everything that the sound depends on.
    pub(crate) fn artifact(&self) -> String {
        let hash = Sha256::digest(format!("{}\n{}", self.style, self.query()));
        let hash = hash.iter().take(HASH_BYTES);
        let name: String = hash.map(|byte| format!("{byte:02x}")).collect();
        format!("{name}.wav")
    }

    fn applied(&self) -> Vec<f64> {
        let mut edited = self.pitch.iter().flatten();
        engine_pitches(&self.query)
            .map(|original| match edited.next() {
                Some(pitch) if is_voiced(original) && is_voiced(*pitch) => *pitch,
                _ => original,
            })
            .collect()
    }
}

fn moras(query: &Value) -> impl Iterator<Item = &Value> {
    let phrases = query["accent_phrases"].as_array();
    phrases
        .into_iter()
        .flatten()
        .filter_map(|phrase| phrase["moras"].as_array())
        .flatten()
        .filter(|mora| mora.is_object())
}

fn engine_pitches(query: &Value) -> impl Iterator<Item = f64> {
    moras(query).map(|mora| mora["pitch"].as_f64().unwrap_or_default())
}

/// The engine gives a mora without a voice the pitch 0, which must stay.
fn is_voiced(pitch: f64) -> bool {
    pitch > 0.0
}

fn shown(pitch: f64) -> f64 {
    pitch.clamp(MIN_PITCH, MAX_PITCH)
}

/// Whether the engine answered with something that can be shown and sent back.
pub(crate) fn is_query(query: &Value) -> bool {
    let is_phrase = |phrase: &Value| {
        let moras = phrase["moras"].as_array();
        moras.is_some_and(|moras| moras.iter().all(Value::is_object))
    };
    query["accent_phrases"]
        .as_array()
        .is_some_and(|phrases| phrases.iter().all(is_phrase))
}

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use viiiv_plugin::{Ext, Row, ext_of};

use crate::prosody::Prosody;

pub(crate) const ID: &str = "viiiv.voicevox";
pub(crate) const NAMESPACE: &str = "voicevox";
/// Where a line says who speaks it, and the script which voice each speaker has.
pub(crate) const SPEAKER_NAMESPACE: &str = "speaker";
/// Natural logarithms of the frequency, the range of the VOICEVOX editor.
pub(crate) const MIN_PITCH: f64 = 3.0;
pub(crate) const MAX_PITCH: f64 = 6.5;
const SAME_PITCH: f64 = 1e-9;
const HASH_BYTES: usize = 16;

/// The ext of the script.
#[derive(Default, Serialize, Deserialize)]
pub(crate) struct Setup {
    /// A prosody stays in its line when the plugin that made it is gone, so it can be turned off here too.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) ignores_prosody: bool,
}

impl Setup {
    pub(crate) fn of(settings: &[Ext]) -> Self {
        let ext = ext_of(settings, NAMESPACE);
        ext.and_then(|ext| serde_json::from_str(ext).ok())
            .unwrap_or_default()
    }
}

/// The ext of one row.
#[derive(Default, Serialize, Deserialize)]
pub(crate) struct Voice {
    /// Only if the line has another voice than its speaker.
    #[serde(default, rename = "style", skip_serializing_if = "Option::is_none")]
    own: Option<u32>,
    #[serde(skip)]
    style: u32,
    /// In the way of the engine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reading: Option<Reading>,
    /// In the way of a prosody. The other one stays, so nothing is lost while a prosody is used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    guided: Option<Reading>,
    /// What the line has to be spoken with now.
    #[serde(skip)]
    prosody: Option<Prosody>,
}

/// What the engine made of `text`, with the pitches that a person changed.
#[derive(Serialize, Deserialize)]
pub(crate) struct Reading {
    text: String,
    style: u32,
    /// The id of the prosody that is in `query`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    prosody: Option<String>,
    query: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pitch: Option<Vec<f64>>,
}

impl Voice {
    /// `settings` is the ext of the script.
    pub(crate) fn of(row: &Row, settings: &[Ext]) -> Option<Self> {
        let mut voice = Self::kept(row);
        voice.style = voice.own.or_else(|| style_of_speaker(row, settings))?;
        if !Setup::of(settings).ignores_prosody {
            voice.prosody = Prosody::of(row);
        }
        Some(voice)
    }

    /// Keeps the reading of the previous voice, which is out of date until the engine answers.
    pub(crate) fn assign(row: &Row, style: u32) -> Self {
        Self {
            own: Some(style),
            style,
            ..Self::kept(row)
        }
    }

    fn kept(row: &Row) -> Self {
        let ext = ext_of(&row.ext, NAMESPACE);
        ext.and_then(|ext| serde_json::from_str(ext).ok())
            .unwrap_or_default()
    }

    pub(crate) fn style(&self) -> u32 {
        self.style
    }

    pub(crate) fn prosody(&self) -> Option<&Prosody> {
        self.prosody.as_ref()
    }

    /// The reading that is heard, if it still belongs to the text, the style and the prosody.
    pub(crate) fn current(&self, text: &str) -> Option<&Reading> {
        let Some(prosody) = &self.prosody else {
            return self.unguided(text);
        };
        let is_current = |reading: &&Reading| {
            self.fits(reading, text) && reading.prosody.as_deref() == Some(prosody.id())
        };
        self.guided.as_ref().filter(is_current)
    }

    pub(crate) fn current_mut(&mut self, text: &str) -> Option<&mut Reading> {
        self.current(text)?;
        match self.prosody {
            Some(_) => self.guided.as_mut(),
            None => self.reading.as_mut(),
        }
    }

    /// The reading of the engine alone, if it still belongs to the text and the style.
    pub(crate) fn unguided(&self, text: &str) -> Option<&Reading> {
        let reading = self.reading.as_ref();
        reading.filter(|reading| self.fits(reading, text))
    }

    fn fits(&self, reading: &Reading, text: &str) -> bool {
        reading.text == text && reading.style == self.style
    }

    pub(crate) fn is_outdated(&self, text: &str) -> bool {
        self.reading.is_some() && self.unguided(text).is_none()
    }

    pub(crate) fn read(self, text: String, query: Value) -> Self {
        let reading = Reading::new(text, self.style, None, query, self.reading);
        Self {
            guided: self.guided.filter(|guided| guided.text == reading.text),
            reading: Some(reading),
            ..self
        }
    }

    /// `phrases` is what the engine made of the reading of the prosody. Nothing if they do not fit together.
    pub(crate) fn guide(self, text: &str, phrases: Value) -> Option<Self> {
        let prosody = self.prosody.as_ref()?;
        let phrases = prosody.apply(phrases)?;
        let mut query = self.unguided(text)?.query.clone();
        let fields = query.as_object_mut()?;
        fields.insert("accent_phrases".into(), phrases);
        let id = Some(prosody.id().to_owned());
        let guided = Reading::new(text.to_owned(), self.style, id, query, self.guided);
        Some(Self {
            guided: Some(guided),
            ..self
        })
    }
}

fn style_of_speaker(row: &Row, settings: &[Ext]) -> Option<u32> {
    let parse = |ext: &[Ext]| -> Option<Value> {
        serde_json::from_str(ext_of(ext, SPEAKER_NAMESPACE)?).ok()
    };
    let (line, cast) = (parse(&row.ext)?, parse(settings)?);
    let id = line["speaker"].as_str()?;
    let mut speakers = cast["speakers"].as_array()?.iter();
    let speaker = speakers.find(|speaker| speaker["id"] == id)?;
    speaker["voices"][ID].as_str()?.parse().ok()
}

impl Reading {
    /// Pitches that a person changed in `old` stay if the same voice speaks the same moras in the same way.
    fn new(
        text: String,
        style: u32,
        prosody: Option<String>,
        query: Value,
        old: Option<Self>,
    ) -> Self {
        let mut reading = Self {
            text,
            style,
            prosody,
            query,
            pitch: None,
        };
        if let Some(old) = old
            && old.style == style
            && old.prosody == reading.prosody
            && old.labels() == reading.labels()
        {
            reading.pitch = old.pitch;
        }
        reading
    }

    pub(crate) fn style(&self) -> u32 {
        self.style
    }

    pub(crate) fn labels(&self) -> Vec<String> {
        let text = |mora: &Value| mora["text"].as_str().unwrap_or_default().to_owned();
        moras(&self.query).map(text).collect()
    }

    /// Before a person changed them, for display.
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

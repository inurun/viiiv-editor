use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use viiiv_plugin::{Dial, DialValues, Ext, Row, SpeakerVoice, ext_of, speaker_voice};

use crate::texts;

pub(crate) const ID: &str = "viiiv.coeiroink";
pub(crate) const NAMESPACE: &str = "coeiroink";
/// The rate that the app works at, so nothing is resampled on the way.
const SAMPLING_RATE: u32 = 44_100;
const HASH_BYTES: usize = 16;
/// What the app returns for a pause and for the end of a question. Neither has an accent.
const SIGNS: [&str; 2] = ["_", "?"];

const SPEED: usize = 0;
const PITCH: usize = 1;
const INTONATION: usize = 2;
const VOLUME: usize = 3;
const PRE_SILENCE: usize = 4;
const POST_SILENCE: usize = 5;

pub(crate) const DIALS: [Dial; 6] = [
    dial("speed", texts::speed, 0.5, 2.0, 1.0),
    dial("pitch", texts::pitch, -0.15, 0.15, 0.0),
    dial("intonation", texts::intonation, 0.0, 2.0, 1.0),
    dial("volume", texts::volume, 0.0, 2.0, 1.0),
    dial("pre-silence", texts::pre_silence, 0.0, 1.5, 0.1),
    dial("post-silence", texts::post_silence, 0.0, 1.5, 0.1),
];

const fn dial(
    slot: &'static str,
    label: fn(f64) -> viiiv_plugin::Text,
    min: f64,
    max: f64,
    usual: f64,
) -> Dial {
    Dial {
        slot,
        label,
        min,
        max,
        usual,
    }
}

/// A style of a speaker, as `<speaker>:<style>`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub(crate) struct StyleKey {
    speaker: String,
    style: i64,
}

impl StyleKey {
    pub(crate) fn new(speaker: &str, style: i64) -> Self {
        Self {
            speaker: speaker.into(),
            style,
        }
    }

    pub(crate) fn parse(text: &str) -> Option<Self> {
        let (speaker, style) = text.rsplit_once(':')?;
        let style = style.parse().ok()?;
        (!speaker.is_empty()).then(|| Self::new(speaker, style))
    }
}

impl fmt::Display for StyleKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.speaker, self.style)
    }
}

impl From<StyleKey> for String {
    fn from(key: StyleKey) -> Self {
        key.to_string()
    }
}

impl TryFrom<String> for StyleKey {
    type Error = &'static str;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        Self::parse(&text).ok_or("not a style")
    }
}

/// The ext of the script.
#[derive(Default, Serialize, Deserialize)]
pub(crate) struct Setup {
    #[serde(default, skip_serializing_if = "DialValues::is_empty")]
    pub(crate) dials: DialValues,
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
pub(crate) struct Line {
    /// Only if the line has another voice than its speaker.
    #[serde(default, rename = "style", skip_serializing_if = "Option::is_none")]
    pub(crate) own: Option<StyleKey>,
    #[serde(default, skip_serializing_if = "DialValues::is_empty")]
    pub(crate) dials: DialValues,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reading: Option<Reading>,
}

/// How the app reads `text`, whoever speaks it, with the accents that a person changed.
#[derive(Serialize, Deserialize)]
struct Reading {
    text: String,
    detail: Vec<Vec<Mora>>,
    /// Of the moras that have one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    accents: Option<Vec<u8>>,
}

#[derive(Serialize, Deserialize)]
struct Mora {
    phoneme: String,
    hira: String,
    accent: u8,
}

/// A line with everything that it is spoken with.
pub(crate) struct Voice {
    pub(crate) key: StyleKey,
    /// The voice of the speaker, if there is one.
    pub(crate) of_speaker: Option<StyleKey>,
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

    /// Accents that a person changed stay if the moras are the same.
    pub(crate) fn read(&mut self, text: &str, answer: &str) -> Option<()> {
        #[derive(Deserialize)]
        struct Prosody {
            detail: Vec<Vec<Mora>>,
        }
        let Prosody { detail } = serde_json::from_str(answer).ok()?;
        let mut reading = Reading {
            text: text.into(),
            detail,
            accents: None,
        };
        if let Some(old) = self.reading.take()
            && old.labels() == reading.labels()
        {
            reading.accents = old.accents;
        }
        self.reading = Some(reading);
        Some(())
    }
}

impl Voice {
    /// Nothing if nobody has given the line a voice of this app.
    pub(crate) fn of(row: &Row, settings: &[Ext]) -> Option<Self> {
        let line = Line::of(row);
        let of_speaker = match speaker_voice(row, settings, ID) {
            SpeakerVoice::Unset => None,
            SpeakerVoice::Here(key) => StyleKey::parse(&key),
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

    fn reading(&self) -> Option<&Reading> {
        let reading = self.line.reading.as_ref();
        reading.filter(|reading| reading.text == self.text)
    }

    pub(crate) fn is_outdated(&self) -> bool {
        self.line.reading.is_some() && self.reading().is_none()
    }

    pub(crate) fn is_edited(&self) -> bool {
        self.reading().is_some_and(|it| it.accents.is_some())
    }

    /// The labels of the moras, their accents and those of the app.
    pub(crate) fn accents(&self) -> Option<(Vec<String>, Vec<f64>, Vec<f64>)> {
        let reading = self.reading()?;
        let labels = reading.labels().into_iter().map(Into::into);
        let accents = |values: Vec<u8>| values.into_iter().map(f64::from).collect();
        Some((
            labels.collect(),
            accents(reading.applied()),
            accents(reading.original()),
        ))
    }

    /// `values` are those of the first moras. Nothing if there is no reading for them.
    pub(crate) fn edit(&mut self, values: &[f64]) -> Option<()> {
        self.reading()?;
        let reading = self.line.reading.as_mut()?;
        let mut accents = reading.applied();
        for (accent, value) in accents.iter_mut().zip(values) {
            *accent = u8::from(*value >= 0.5);
        }
        reading.accents = (accents != reading.original()).then_some(accents);
        Some(())
    }

    pub(crate) fn reset(&mut self) {
        if let Some(reading) = &mut self.line.reading {
            reading.accents = None;
        }
    }

    /// The body of `POST /v1/synthesis`.
    pub(crate) fn body(&self) -> String {
        let value = |at: usize| DIALS[at].value(&self.levels());
        let mut body = json!({
            "speakerUuid": self.key.speaker,
            "styleId": self.key.style,
            "text": self.text,
            "speedScale": value(SPEED),
            "pitchScale": value(PITCH),
            "intonationScale": value(INTONATION),
            "volumeScale": value(VOLUME),
            "prePhonemeLength": value(PRE_SILENCE),
            "postPhonemeLength": value(POST_SILENCE),
            "outputSamplingRate": SAMPLING_RATE,
        });
        // The app reads the text in the same way by itself.
        if let Some(reading) = self.reading().filter(|_| self.is_edited()) {
            body["prosodyDetail"] = reading.detail();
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

impl Reading {
    fn moras(&self) -> impl Iterator<Item = &Mora> {
        self.detail.iter().flatten().filter(|mora| mora.is_said())
    }

    fn labels(&self) -> Vec<&str> {
        self.moras().map(|mora| mora.hira.as_str()).collect()
    }

    fn original(&self) -> Vec<u8> {
        self.moras().map(|mora| mora.accent.min(1)).collect()
    }

    fn applied(&self) -> Vec<u8> {
        let mut edited = self.accents.iter().flatten();
        let original = self.original().into_iter();
        original
            .map(|accent| edited.next().map_or(accent, |edited| (*edited).min(1)))
            .collect()
    }

    fn detail(&self) -> Value {
        let mut accents = self.applied().into_iter();
        let mora = |mora: &Mora| {
            let accent = (!mora.is_said()).then_some(mora.accent);
            let accent = accent.or_else(|| accents.next());
            json!({ "phoneme": mora.phoneme, "hira": mora.hira, "accent": accent })
        };
        let mut mora = mora;
        let phrases = self.detail.iter();
        phrases
            .map(|phrase| phrase.iter().map(&mut mora).collect::<Value>())
            .collect()
    }
}

impl Mora {
    fn is_said(&self) -> bool {
        !SIGNS.contains(&self.phoneme.as_str())
    }
}

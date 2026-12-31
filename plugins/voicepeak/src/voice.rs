use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use viiiv_plugin::{Dial, DialValues, Ext, Row, SpeakerVoice, ext_of, speaker_voice};

use crate::texts;

pub(crate) const ID: &str = "viiiv.voicepeak";
pub(crate) const NAMESPACE: &str = "voicepeak";
/// What the app takes at once.
pub(crate) const MAX_CHARS: usize = 140;
/// The app takes more, but it sounds the same.
pub(crate) const MAX_EMOTION: f64 = 100.0;
const HASH_BYTES: usize = 16;

const SPEED: Dial = Dial {
    slot: "speed",
    label: texts::speed,
    min: 50.0,
    max: 200.0,
    usual: 100.0,
};
const PITCH: Dial = Dial {
    slot: "pitch",
    label: texts::pitch,
    min: -300.0,
    max: 300.0,
    usual: 0.0,
};
pub(crate) const DIALS: [Dial; 2] = [SPEED, PITCH];

/// The ext of the script.
#[derive(Default, Serialize, Deserialize)]
pub(crate) struct Setup {
    #[serde(default, skip_serializing_if = "DialValues::is_empty")]
    pub(crate) dials: DialValues,
    /// By narrator and then by emotion.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) emotions: BTreeMap<String, DialValues>,
}

impl Setup {
    pub(crate) fn of(settings: &[Ext]) -> Self {
        let ext = ext_of(settings, NAMESPACE);
        ext.and_then(|ext| serde_json::from_str(ext).ok())
            .unwrap_or_default()
    }

    pub(crate) fn emotion(&self, narrator: &str, emotion: &str) -> f64 {
        let levels = self.emotions.get(narrator);
        levels
            .and_then(|levels| levels.get(emotion))
            .map_or(0.0, |level| fit(*level))
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.dials.is_empty() && self.emotions.is_empty()
    }
}

/// The ext of one row.
#[derive(Default, Serialize, Deserialize)]
pub(crate) struct Line {
    /// Only if the line has another voice than its speaker.
    #[serde(default, rename = "voice", skip_serializing_if = "Option::is_none")]
    pub(crate) own: Option<String>,
    #[serde(default, skip_serializing_if = "DialValues::is_empty")]
    pub(crate) dials: DialValues,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    emotions: Option<OwnEmotions>,
}

#[derive(Serialize, Deserialize)]
struct OwnEmotions {
    /// Another narrator has other emotions.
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
    pub(crate) narrator: String,
    pub(crate) of_speaker: Option<String>,
    pub(crate) line: Line,
    pub(crate) setup: Setup,
    text: String,
}

/// The app reads only the first line of a text, and the Host takes no control characters.
pub(crate) fn sayable(text: &str) -> String {
    let text = text.replace("\r\n", " ");
    text.replace(char::is_control, " ").trim().to_owned()
}

pub(crate) fn fit(level: f64) -> f64 {
    if level.is_finite() {
        level.round().clamp(0.0, MAX_EMOTION)
    } else {
        0.0
    }
}

impl Voice {
    /// Nothing if nobody has given the line a voice of this app.
    pub(crate) fn of(row: &Row, settings: &[Ext]) -> Option<Self> {
        let line = Line::of(row);
        let of_speaker = match speaker_voice(row, settings, ID) {
            SpeakerVoice::Unset => None,
            SpeakerVoice::Here(narrator) => Some(narrator),
            SpeakerVoice::Elsewhere => return None,
        };
        Some(Self {
            narrator: line.own.clone().or_else(|| of_speaker.clone())?,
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
    pub(crate) fn own_emotions(&self) -> Option<&DialValues> {
        let own = self.line.emotions.as_ref();
        let own = own.filter(|own| own.voice == self.narrator);
        own.map(|own| &own.levels).filter(|it| !it.is_empty())
    }

    pub(crate) fn emotion(&self, name: &str) -> f64 {
        let own = self.own_emotions().and_then(|own| own.get(name));
        own.map_or_else(|| self.inherited_emotion(name), |level| fit(*level))
    }

    pub(crate) fn inherited_emotion(&self, name: &str) -> f64 {
        self.setup.emotion(&self.narrator, name)
    }

    pub(crate) fn set_emotions(&mut self, levels: DialValues) {
        let voice = self.narrator.clone();
        self.line.emotions = Some(OwnEmotions { voice, levels }).filter(|it| !it.levels.is_empty());
    }

    /// The emotions that are heard.
    pub(crate) fn emotions(&self) -> BTreeMap<&str, f64> {
        let of_script = self.setup.emotions.get(&self.narrator);
        let names = of_script
            .into_iter()
            .chain(self.own_emotions())
            .flat_map(BTreeMap::keys);
        names
            .map(|name| (&**name, self.emotion(name)))
            .filter(|(_, level)| *level > 0.0)
            .collect()
    }

    /// The values of the command that speaks, except for the file.
    pub(crate) fn values(&self) -> [String; 5] {
        let emotions = self.emotions().into_iter();
        let emotions: Vec<_> = emotions
            .map(|(name, level)| format!("{name}={level}"))
            .collect();
        let whole = |dial: &Dial| dial.value(&self.levels()).round().to_string();
        [
            self.text.clone(),
            self.narrator.clone(),
            // Without any, the Host leaves out the option, on which the app would crash.
            emotions.join(","),
            whole(&SPEED),
            whole(&PITCH),
        ]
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

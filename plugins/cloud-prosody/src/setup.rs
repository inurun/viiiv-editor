use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use viiiv_plugin::{Ext, Text, ext_of};

use crate::{NAMESPACE, texts};

/// The limits of the cloud.
const MAX_CAPTION_CHARS: usize = 300;
const MAX_WORDS: usize = 100;
const MAX_SURFACE_CHARS: usize = 32;
const MAX_READING_CHARS: usize = 64;
const MAX_NUCLEUS: u32 = 64;

/// How a line is spoken.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Style {
    Plain,
    Happy,
    Angry,
    Sad,
    Surprised,
    Whispering,
    Sleepy,
    /// In the words of the person.
    Own(String),
}

type Preset = (Style, &'static str, fn() -> Text, Option<&'static str>);

/// The value and the label of each style, and what it is called for the cloud, which understands Japanese.
pub(crate) const PRESETS: [Preset; 7] = [
    (Style::Plain, "plain", texts::plain, None),
    (
        Style::Happy,
        "happy",
        texts::happy,
        Some(
            "明るく元気で、喜びがあふれる話し方。弾むようなリズムで抑揚を大きく使い、テンポはやや速め。",
        ),
    ),
    (
        Style::Angry,
        "angry",
        texts::angry,
        Some("怒って声を荒らげる話し方。強く押し出すような声で語気を強め、鋭く言い切る。"),
    ),
    (
        Style::Sad,
        "sad",
        texts::sad,
        Some(
            "悲しげで沈んだ話し方。声を落とし、ゆっくりと途切れがちに話し、最後は消え入るように。",
        ),
    ),
    (
        Style::Surprised,
        "surprised",
        texts::surprised,
        Some("驚いて息をのむような話し方。声が上ずり、抑揚が大きく、テンポは速め。"),
    ),
    (
        Style::Whispering,
        "whispering",
        texts::whispering,
        Some("ささやくような静かな話し方。息まじりの小さな声で、ゆっくり落ち着いて話す。"),
    ),
    (
        Style::Sleepy,
        "sleepy",
        texts::sleepy,
        Some(
            "眠たげでのんびりした話し方。ゆっくりと間延びした調子で、抑揚は小さくなだらかに、トーンは低めに落ち着いて話す。",
        ),
    ),
];

impl Style {
    pub(crate) fn preset(value: &str) -> Option<Self> {
        let mut presets = PRESETS.iter();
        let (style, ..) = presets.find(|(_, name, ..)| *name == value)?;
        Some(style.clone())
    }

    /// Nothing if the text says nothing.
    pub(crate) fn own(text: &str) -> Result<Option<Self>, Text> {
        let text = text.trim();
        if text.chars().count() > MAX_CAPTION_CHARS {
            return Err(texts::too_many_characters(MAX_CAPTION_CHARS));
        }
        Ok((!text.is_empty()).then(|| Self::Own(text.into())))
    }

    pub(crate) fn caption(&self) -> Option<&str> {
        match self {
            Self::Own(text) => Some(text),
            preset => PRESETS.iter().find(|(style, ..)| style == preset)?.3,
        }
    }
}

/// A word as the cloud takes it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Word {
    pub(crate) surface: String,
    pub(crate) reading: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) accent_nucleus: Option<u32>,
}

/// The ext of the script. A check takes it along, so all lines get the same.
#[derive(Clone, Default, Serialize, Deserialize)]
pub(crate) struct Setup {
    /// Of the lines that have none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) style: Option<Style>,
    /// Those without a surface or a reading are not finished yet.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) words: BTreeMap<u32, Word>,
}

pub(crate) enum Part {
    Surface,
    Reading,
    Accent,
}

impl Setup {
    pub(crate) fn of(settings: &[Ext]) -> Self {
        let setup = ext_of(settings, NAMESPACE).and_then(|ext| serde_json::from_str(ext).ok());
        let mut setup: Self = setup.unwrap_or_default();
        while setup.words.len() > MAX_WORDS {
            setup.words.pop_last();
        }
        setup
    }

    pub(crate) fn dictionary(&self) -> impl Iterator<Item = &Word> {
        let words = self.words.values();
        words.filter(|word| !word.surface.is_empty() && !word.reading.is_empty())
    }

    pub(crate) fn add_word(&mut self) -> Result<(), Text> {
        if self.words.len() == MAX_WORDS {
            return Err(texts::too_many_words(MAX_WORDS));
        }
        let last = self.words.last_key_value().map_or(0, |(id, _)| *id);
        let id = last
            .checked_add(1)
            .ok_or_else(|| texts::too_many_words(MAX_WORDS))?;
        let word = Word {
            surface: String::new(),
            reading: String::new(),
            accent_nucleus: None,
        };
        self.words.insert(id, word);
        Ok(())
    }

    pub(crate) fn edit_word(&mut self, id: u32, part: &Part, text: &str) -> Result<(), Text> {
        let word = self.words.get_mut(&id).ok_or_else(texts::word_gone)?;
        let text = text.trim();
        match part {
            Part::Surface => {
                if text.chars().count() > MAX_SURFACE_CHARS {
                    return Err(texts::too_many_characters(MAX_SURFACE_CHARS));
                }
                word.surface = text.into();
            }
            Part::Reading => {
                let reading: String = text.chars().map(to_katakana).collect();
                if reading.chars().count() > MAX_READING_CHARS {
                    return Err(texts::too_many_characters(MAX_READING_CHARS));
                }
                if !reading.chars().all(|c| matches!(c, 'ァ'..='ヴ' | 'ー')) {
                    return Err(texts::write_kana());
                }
                word.reading = reading;
            }
            Part::Accent if text.is_empty() => word.accent_nucleus = None,
            Part::Accent => {
                let nucleus = text.parse().ok().filter(|nucleus| *nucleus <= MAX_NUCLEUS);
                word.accent_nucleus =
                    Some(nucleus.ok_or_else(|| texts::write_accent(MAX_NUCLEUS))?);
            }
        }
        Ok(())
    }
}

fn to_katakana(c: char) -> char {
    match c {
        'ぁ'..='ゔ' => char::from_u32(c as u32 + 0x60).unwrap_or(c),
        c => c,
    }
}

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use viiiv_plugin::{Row, ext_of};

use crate::NAMESPACE;
use crate::setup::{Setup, Style, Word};

const PROTOCOL_VERSION: u32 = 1;
const MAX_TEXT_CHARS: usize = 200;
const HASH_BYTES: usize = 16;
/// The mean `log_f0` of the voice of the cloud in its usual style. It is measured, so a new voice needs a new one.
const USUAL_LEVEL: f64 = 5.6086;

pub(crate) const TOO_LONG: &str = "longer than 200 characters";
pub(crate) const IS_OFF: &str = "prosody is turned off";
pub(crate) const IS_UNREADABLE: &str = "the viiiv Cloud can’t read these lines";
pub(crate) const IS_FRESH: &str = "prosody is up to date";
pub(crate) const CANNOT_READ: &str =
    "The viiiv Cloud can’t read this line. Change the text or add its words to the dictionary";
const NOT_ANSWERED: &str = "The viiiv Cloud did not answer for this line. Extract it again";
const UNEXPECTED: &str = "Can’t read the answer of the viiiv Cloud for this line";

/// The ext of one row, which plugins with voices read.
#[derive(Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Line {
    /// Only if it is another one than that of the script.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) style: Option<Style>,
    /// Voices are made without the prosody, which stays here.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) is_off: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) prosody: Option<Prosody>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    unreadable: Option<Unreadable>,
}

/// What the cloud could not read. Asking again about the same costs as much and changes nothing.
#[derive(PartialEq, Serialize, Deserialize)]
struct Unreadable {
    text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    words: Vec<Word>,
}

/// How the cloud speaks `text`. It says nothing about any other text.
#[derive(PartialEq, Serialize, Deserialize)]
pub(crate) struct Prosody {
    /// The same only if everything that is heard is the same.
    id: String,
    #[serde(flatten)]
    source: Source,
    #[serde(flatten)]
    sound: Sound,
}

/// Everything that the prosody was made from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Source {
    text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    caption: Option<String>,
    /// Those of the dictionary that are in the text.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    words: Vec<Word>,
}

#[derive(PartialEq, Serialize, Deserialize)]
struct Sound {
    /// The mean `log_f0` that the voice has without a style. Only with one, since otherwise there is nothing to compare.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    level: Option<f64>,
    phrases: Vec<Phrase>,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Phrase {
    moras: Vec<Mora>,
    accent: u32,
    /// The accent is from the dictionary and wins over the pitches.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    is_locked: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    is_question: bool,
    /// The text has a mark after it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    is_paused: bool,
    /// Seconds of silence after it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pause: Option<f64>,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Mora {
    text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    consonant: Option<String>,
    vowel: String,
    /// Seconds of the consonant and the vowel together.
    length: f64,
    /// Natural logarithm of the frequency. Nothing without a voice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    log_f0: Option<f64>,
}

/// Whether the prosody still belongs to its line.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Freshness {
    Fresh,
    OtherText,
    /// It is still used until it is extracted again.
    OtherStyle,
}

impl Line {
    pub(crate) fn of(row: &Row) -> Self {
        let ext = ext_of(&row.ext, NAMESPACE);
        ext.and_then(|ext| serde_json::from_str(ext).ok())
            .unwrap_or_default()
    }

    pub(crate) fn source(&self, row: &Row, setup: &Setup) -> Source {
        let style = self.style.as_ref().or(setup.style.as_ref());
        let words = setup.dictionary();
        let words = words.filter(|word| row.text.contains(&word.surface));
        Source {
            text: row.text.clone(),
            caption: style.and_then(Style::caption).map(Into::into),
            words: words.cloned().collect(),
        }
    }

    pub(crate) fn is_unreadable(&self, source: &Source) -> bool {
        let unreadable = self.unreadable.as_ref();
        unreadable.is_some_and(|it| it.text == source.text && it.words == source.words)
    }

    pub(crate) fn clear(&mut self) {
        *self = Self {
            style: self.style.take(),
            ..Self::default()
        };
    }

    /// Takes over what the cloud says about the line, or tells why there is no prosody.
    pub(crate) fn hear(
        &mut self,
        answers: &mut Answers,
        row: u64,
        source: &Source,
    ) -> Result<(), String> {
        self.unreadable = None;
        match answers.take(row, source) {
            Ok(sound) => {
                self.prosody = Some(Prosody::new(source.clone(), sound)?);
                Ok(())
            }
            Err(Failure::Unreadable) => {
                let Source { text, words, .. } = source.clone();
                self.unreadable = Some(Unreadable { text, words });
                Err(CANNOT_READ.into())
            }
            Err(Failure::Other(reason)) => Err(reason),
        }
    }

    pub(crate) fn freshness(&self, row: &Row, setup: &Setup) -> Option<Freshness> {
        let made_from = &self.prosody.as_ref()?.source;
        Some(if made_from.text != row.text {
            Freshness::OtherText
        } else if *made_from != self.source(row, setup) {
            Freshness::OtherStyle
        } else {
            Freshness::Fresh
        })
    }
}

/// What to extract for a line of a check, or why it is left out.
pub(crate) fn wanted(row: &Row, setup: &Setup) -> Result<(Line, Source), &'static str> {
    let line = Line::of(row);
    if line.is_off {
        return Err(IS_OFF);
    }
    if line.freshness(row, setup) == Some(Freshness::Fresh) {
        return Err(IS_FRESH);
    }
    let source = line.source(row, setup);
    source.check()?;
    if line.is_unreadable(&source) {
        return Err(IS_UNREADABLE);
    }
    Ok((line, source))
}

impl Source {
    pub(crate) fn check(&self) -> Result<(), &'static str> {
        let is_long = self.text.chars().count() > MAX_TEXT_CHARS;
        if is_long { Err(TOO_LONG) } else { Ok(()) }
    }
}

/// The body of a request about lines, each with the id of its row.
pub(crate) fn question<'a>(
    items: impl Iterator<Item = (u64, &'a Source)>,
    setup: &Setup,
) -> String {
    let items = items.map(|(id, Source { text, caption, .. })| {
        let mut item = json!({ "id": id.to_string(), "text": text });
        if let Some(caption) = caption {
            item["caption"] = caption.as_str().into();
        }
        item
    });
    let mut body = json!({
        "protocol_version": PROTOCOL_VERSION,
        "items": items.collect::<Vec<_>>(),
    });
    let dictionary: Vec<_> = setup.dictionary().collect();
    if !dictionary.is_empty() {
        body["dictionary"] = json!(dictionary);
    }
    body.to_string()
}

/// What the cloud found for each row.
pub(crate) struct Answers(HashMap<String, Value>);

impl Answers {
    pub(crate) fn parse(output: &str) -> Option<Self> {
        #[derive(Deserialize)]
        struct Response {
            items: Vec<Value>,
        }
        let Response { items } = serde_json::from_str(output).ok()?;
        let items = items
            .into_iter()
            .filter_map(|item| Some((item["id"].as_str()?.to_owned(), item)));
        Some(Self(items.collect()))
    }

    /// Every other line of the same answer is still good if this one is not.
    fn take(&mut self, row: u64, source: &Source) -> Result<Sound, Failure> {
        let other = |reason: &str| Failure::Other(reason.into());
        let item = self.0.remove(&row.to_string());
        let item = item.ok_or_else(|| other(NOT_ANSWERED))?;
        let item: Item = serde_json::from_value(item).map_err(|_| other(UNEXPECTED))?;
        match item {
            Item::Error { error } if error.code == "reading_failed" => Err(Failure::Unreadable),
            Item::Error { error } => Err(Failure::Other(format!(
                "The viiiv Cloud could not extract the prosody of this line ({}). Try again, or change the text",
                error.code
            ))),
            Item::Ok(spoken) => {
                let phrases = spoken.phrases().ok_or_else(|| other(UNEXPECTED))?;
                let level = source.caption.is_some().then_some(USUAL_LEVEL);
                Ok(Sound { level, phrases })
            }
        }
    }
}

enum Failure {
    /// The same line fails again.
    Unreadable,
    Other(String),
}

impl Prosody {
    fn new(source: Source, sound: Sound) -> Result<Self, String> {
        let json = serde_json::to_vec(&sound).map_err(|error| error.to_string())?;
        let hash = Sha256::digest(json);
        let hash = hash.iter().take(HASH_BYTES);
        Ok(Self {
            id: hash.map(|byte| format!("{byte:02x}")).collect(),
            source,
            sound,
        })
    }
}

#[derive(Deserialize)]
#[serde(tag = "status", rename_all = "kebab-case")]
enum Item {
    Ok(Spoken),
    Error { error: ItemError },
}

#[derive(Deserialize)]
struct ItemError {
    code: String,
}

#[derive(Deserialize)]
struct Spoken {
    prosody: Measured,
    accent_phrases: Vec<ReadPhrase>,
    #[serde(default)]
    locked_phrase_indices: Vec<usize>,
}

#[derive(Deserialize)]
struct Measured {
    moras: Vec<MeasuredMora>,
    pauses: Vec<MeasuredPause>,
}

#[derive(Deserialize)]
struct MeasuredMora {
    start: f64,
    end: f64,
    log_f0: Option<f64>,
}

#[derive(Deserialize)]
struct MeasuredPause {
    after_mora: usize,
    sec: f64,
}

#[derive(Deserialize)]
struct ReadPhrase {
    moras: Vec<ReadMora>,
    accent: u32,
    #[serde(default)]
    pause_mora: Option<Value>,
    #[serde(default)]
    is_interrogative: bool,
}

#[derive(Deserialize)]
struct ReadMora {
    text: String,
    #[serde(default)]
    consonant: Option<String>,
    vowel: String,
}

impl Spoken {
    /// Nothing unless each mora has exactly one measurement.
    fn phrases(self) -> Option<Vec<Phrase>> {
        let pauses = self.prosody.pauses.into_iter();
        let mut pauses: HashMap<_, _> = pauses.map(|it| (it.after_mora, it.sec)).collect();
        let mut measured = self.prosody.moras.into_iter();
        let mut phrases = Vec::with_capacity(self.accent_phrases.len());
        let mut count = 0;
        for (index, phrase) in self.accent_phrases.into_iter().enumerate() {
            count += phrase.moras.len();
            let moras = phrase.moras.into_iter().map(|mora| {
                let MeasuredMora { start, end, log_f0 } = measured.next()?;
                Some(Mora {
                    text: mora.text,
                    consonant: mora.consonant,
                    vowel: mora.vowel,
                    length: rounded(end - start),
                    log_f0,
                })
            });
            phrases.push(Phrase {
                moras: moras.collect::<Option<_>>()?,
                accent: phrase.accent,
                is_locked: self.locked_phrase_indices.contains(&index),
                is_question: phrase.is_interrogative,
                is_paused: phrase.pause_mora.is_some(),
                pause: count.checked_sub(1).and_then(|last| pauses.remove(&last)),
            });
        }
        (count > 0 && measured.next().is_none()).then_some(phrases)
    }
}

/// The cloud gives four decimals, and a difference of two has more only by chance.
fn rounded(seconds: f64) -> f64 {
    (seconds * 10_000.0).round() / 10_000.0
}

use serde_json::Value;

use crate::{Ext, Row, ext_of};

/// Where a line says who speaks it, and the script which voice each speaker has.
const NAMESPACE: &str = "speaker";
/// Chosen among the voices to give up the own one of a line.
pub const OF_SPEAKER: &str = "of-speaker";

/// What the speaker of a line has to do with a plugin. It needs `read-ext` for `speaker`.
#[derive(Debug, PartialEq, Eq)]
pub enum SpeakerVoice {
    /// Nobody speaks the line, or somebody without a voice.
    Unset,
    Here(String),
    /// Another plugin speaks the line, even if this one has kept a voice for it.
    Elsewhere,
}

pub fn speaker_voice(row: &Row, settings: &[Ext], plugin: &str) -> SpeakerVoice {
    let find = || {
        let line = parse(&row.ext)?;
        let id = line["speaker"].as_str()?;
        let cast = parse(settings)?;
        let mut speakers = cast["speakers"].as_array()?.iter();
        voice_of(speakers.find(|speaker| speaker["id"] == id)?)
    };
    match find() {
        None => SpeakerVoice::Unset,
        Some((owner, value)) if owner == plugin => SpeakerVoice::Here(value),
        Some(_) => SpeakerVoice::Elsewhere,
    }
}

/// The voices of the plugin that speakers have, each once.
pub fn voices_of_cast(settings: &[Ext], plugin: &str) -> Vec<String> {
    let cast = parse(settings).unwrap_or_default();
    let speakers = cast["speakers"].as_array().into_iter().flatten();
    let mut voices = Vec::new();
    for (owner, value) in speakers.filter_map(voice_of) {
        if owner == plugin && !voices.contains(&value) {
            voices.push(value);
        }
    }
    voices
}

/// Only one plugin speaks for a speaker, and all have to agree on which.
fn voice_of(speaker: &Value) -> Option<(String, String)> {
    let voices = speaker["voices"].as_object()?.iter();
    let voices = voices.filter_map(|(plugin, value)| Some((plugin, value.as_str()?)));
    let (plugin, value) = voices.min_by_key(|(plugin, _)| *plugin)?;
    Some((plugin.clone(), value.to_owned()))
}

fn parse(ext: &[Ext]) -> Option<Value> {
    serde_json::from_str(ext_of(ext, NAMESPACE)?).ok()
}

/// Whether there is something to say, which is not so for `……`. Engines refuse such a text.
pub fn is_spoken(text: &str) -> bool {
    text.contains(|c: char| c.is_alphanumeric() && !matches!(c, 'ー' | 'ｰ'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{RowKind, Time};

    fn ext(value: &str) -> Vec<Ext> {
        vec![Ext {
            namespace: NAMESPACE.into(),
            auto: false,
            value: value.into(),
        }]
    }

    #[test]
    fn one_plugin_speaks_for_a_speaker() {
        let cast = ext(r#"{"speakers":[
            {"id":"a","voices":{"x.b":"1","x.a":"2"}}, {"id":"b","voices":{"x.a":"3"}},
            {"id":"c","voices":{"x.a":"3"}}, {"id":"none"}, {"id":"bad","voices":{"x.a":4}}, 5]}"#);
        let voice = |speaker: &str, plugin| {
            let row = Row {
                id: 1,
                kind: RowKind::Line,
                text: String::new(),
                time: Time::UNSET,
                ext: ext(&format!(r#"{{"speaker":"{speaker}"}}"#)),
            };
            speaker_voice(&row, &cast, plugin)
        };
        assert_eq!(voice("a", "x.a"), SpeakerVoice::Here("2".into()));
        assert_eq!(voice("a", "x.b"), SpeakerVoice::Elsewhere);
        assert_eq!(voice("b", "x.b"), SpeakerVoice::Elsewhere);
        for unset in ["none", "bad", "gone"] {
            assert_eq!(voice(unset, "x.a"), SpeakerVoice::Unset, "{unset}");
        }
        assert_eq!(voices_of_cast(&cast, "x.a"), ["2", "3"]);
        assert!(voices_of_cast(&cast, "x.b").is_empty());
        assert!(voices_of_cast(&ext("["), "x.a").is_empty());
    }

    #[test]
    fn signs_alone_are_not_spoken() {
        for text in ["", " ", "……", "ー", "！？", "♪"] {
            assert!(!is_spoken(text), "{text}");
        }
        for text in ["あ", "……え", "１", "ok"] {
            assert!(is_spoken(text), "{text}");
        }
    }
}

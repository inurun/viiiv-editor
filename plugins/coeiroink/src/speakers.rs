use serde::{Deserialize, Serialize};

use crate::voice::StyleKey;

/// The part of the list of the app that is kept as plugin data.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Speaker {
    speaker_name: String,
    speaker_uuid: String,
    styles: Vec<Style>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Style {
    style_name: String,
    style_id: i64,
}

impl Speaker {
    pub(crate) fn parse(json: &str) -> serde_json::Result<Vec<Self>> {
        serde_json::from_str(json)
    }

    fn keys(&self) -> impl Iterator<Item = (StyleKey, &str)> {
        let key = |style: &Style| StyleKey::new(&self.speaker_uuid, style.style_id);
        let styles = self.styles.iter();
        styles.map(move |style| (key(style), style.style_name.as_str()))
    }
}

/// Every style with its name, where the first one of a speaker needs none.
pub(crate) fn voices(speakers: &[Speaker]) -> Vec<(StyleKey, String)> {
    let label = |speaker: &Speaker, at, style: &str| match at {
        0 => speaker.speaker_name.clone(),
        _ => format!("{} ({style})", speaker.speaker_name),
    };
    listed(speakers, label)
}

pub(crate) fn styles(speakers: &[Speaker]) -> Vec<(StyleKey, String)> {
    let label = |speaker: &Speaker, _, style: &str| format!("{} ({style})", speaker.speaker_name);
    listed(speakers, label)
}

/// The styles of the speaker that has `key`, without the name of the speaker.
pub(crate) fn siblings(speakers: &[Speaker], key: &StyleKey) -> Vec<(StyleKey, String)> {
    let mut speakers = speakers.iter();
    let speaker = speakers.find(|speaker| speaker.keys().any(|(other, _)| other == *key));
    let speaker = speaker.map(std::slice::from_ref).unwrap_or_default();
    listed(speaker, |_, _, style| style.to_owned())
}

fn listed(
    speakers: &[Speaker],
    label: impl Fn(&Speaker, usize, &str) -> String,
) -> Vec<(StyleKey, String)> {
    let mut listed: Vec<(StyleKey, String)> = Vec::new();
    for speaker in speakers {
        for (at, (key, style)) in speaker.keys().enumerate() {
            if listed.iter().all(|(other, _)| *other != key) {
                listed.push((key, label(speaker, at, style)));
            }
        }
    }
    listed
}

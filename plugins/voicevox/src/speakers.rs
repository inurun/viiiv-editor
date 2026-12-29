use serde::{Deserialize, Serialize};

/// The part of `GET /speakers` that is kept as plugin data.
#[derive(Serialize, Deserialize)]
pub(crate) struct Speaker {
    name: String,
    styles: Vec<Style>,
}

#[derive(Serialize, Deserialize)]
struct Style {
    name: String,
    id: u32,
}

impl Speaker {
    pub(crate) fn parse(json: &str) -> serde_json::Result<Vec<Self>> {
        serde_json::from_str(json)
    }
}

/// The same, where the first style of a speaker needs no name.
pub(crate) fn voices(speakers: &[Speaker]) -> Vec<(u32, String)> {
    let mut styles = styles(speakers);
    for speaker in speakers {
        let first = speaker.styles.first();
        let first = first.and_then(|first| styles.iter_mut().find(|(id, _)| *id == first.id));
        if let Some((_, label)) = first {
            label.clone_from(&speaker.name);
        }
    }
    styles
}

/// Style ids with their labels, each id once.
pub(crate) fn styles(speakers: &[Speaker]) -> Vec<(u32, String)> {
    let mut styles: Vec<(u32, String)> = Vec::new();
    for speaker in speakers {
        for style in &speaker.styles {
            if styles.iter().all(|(id, _)| *id != style.id) {
                styles.push((style.id, format!("{} ({})", speaker.name, style.name)));
            }
        }
    }
    styles
}

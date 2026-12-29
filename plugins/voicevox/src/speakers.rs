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

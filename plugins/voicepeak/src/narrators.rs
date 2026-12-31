use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

/// A narrator of the app, as it is kept in the plugin data.
#[derive(Serialize, Deserialize)]
pub(crate) struct Narrator {
    pub(crate) name: String,
    /// Asked for one by one, because the list does not have them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) emotions: Option<Vec<String>>,
}

impl Narrator {
    pub(crate) fn parse(data: &str) -> Option<Vec<Self>> {
        serde_json::from_str(data).ok()
    }
}

/// The app prints one name in each line.
fn names(printed: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for name in printed.lines().map(str::trim) {
        if !name.is_empty() && names.iter().all(|it| it != name) {
            names.push(name.to_owned());
        }
    }
    names
}

/// The output of `--list-narrator`. Emotions that are known stay until they are asked for again.
pub(crate) fn list(printed: &str, mut known: Vec<Narrator>) -> Vec<Narrator> {
    let narrators = names(printed).into_iter().map(|name| {
        let old = known.iter_mut().find(|it| it.name == name);
        Narrator {
            emotions: old.and_then(|it| it.emotions.take()),
            name,
        }
    });
    narrators.collect()
}

/// The output of `--list-emotion`.
pub(crate) fn detail(printed: &str, name: &str, narrators: &mut [Narrator]) {
    // It may be gone from the list meanwhile.
    if let Some(narrator) = narrators.iter_mut().find(|it| it.name == name) {
        narrator.emotions = Some(names(printed));
    }
}

/// Whose emotions to ask for after the list has come, first of those that the script uses and that are unknown.
pub(crate) fn queue(narrators: &[Narrator], used: &[String], most: usize) -> VecDeque<String> {
    let mut all: Vec<_> = narrators.iter().collect();
    all.sort_by_key(|it| (!used.contains(&it.name), it.emotions.is_some()));
    let names = all.into_iter().map(|it| it.name.clone());
    names.take(most).collect()
}

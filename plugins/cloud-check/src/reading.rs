use serde::Deserialize;
use viiiv_plugin::{Row, ext_of};

pub(crate) const NAMESPACE: &str = "voicevox";

/// What the VOICEVOX plugin keeps about a line, as far as it matters here.
#[derive(Deserialize)]
struct Voice {
    reading: Option<Reading>,
}

#[derive(Deserialize)]
struct Reading {
    text: String,
    query: Query,
}

#[derive(Deserialize)]
struct Query {
    accent_phrases: Vec<Phrase>,
}

#[derive(Deserialize)]
struct Phrase {
    moras: Vec<Mora>,
    pause_mora: Option<Mora>,
}

#[derive(Deserialize)]
struct Mora {
    text: String,
}

/// How the engine reads the whole line. Nothing if it has not read this text yet.
pub(crate) fn reading_of(row: &Row) -> Option<String> {
    let voice: Voice = serde_json::from_str(ext_of(&row.ext, NAMESPACE)?).ok()?;
    let reading = voice.reading.filter(|reading| reading.text == row.text)?;
    let mut kana = String::new();
    for phrase in reading.query.accent_phrases {
        kana.extend(phrase.moras.into_iter().map(|mora| mora.text));
        if phrase.pause_mora.is_some() {
            kana.push('、');
        }
    }
    let is_kana = |c: char| matches!(c, 'ぁ'..='ゖ' | 'ァ'..='ヺ');
    let is_sent = kana.contains(is_kana) && !kana.contains(char::is_control);
    is_sent.then_some(kana)
}

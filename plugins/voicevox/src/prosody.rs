use std::f64::consts::LN_2;
use std::ops::Range;

use serde::Deserialize;
use serde_json::{Value, json};
use viiiv_plugin::{Row, ext_of};

use crate::voice::{MAX_PITCH, MIN_PITCH};

pub(crate) const NAMESPACE: &str = "cloud-prosody";

/// How far the mean pitch of a line may leave that of the engine. Higher voices stop rising at some pitch.
const MAX_SHIFT: f64 = 2.0 * LN_2 / 12.0;
const MORA_SECONDS: (f64, f64) = (0.02, 1.0);
const PAUSE_SECONDS: (f64, f64) = (0.05, 2.0);
/// Pitches that differ less have no shape.
const FLAT: f64 = 1e-6;

/// What the plugin for prosody keeps about a line, as far as it matters here.
#[derive(Deserialize)]
struct Line {
    #[serde(default)]
    is_off: bool,
    prosody: Option<Prosody>,
}

/// How a line is to be spoken, in its own reading.
#[derive(Deserialize)]
pub(crate) struct Prosody {
    id: String,
    text: String,
    /// The mean `log_f0` that its voice has without a style.
    level: Option<f64>,
    phrases: Vec<Phrase>,
}

#[derive(Deserialize)]
struct Phrase {
    moras: Vec<Mora>,
    accent: u32,
    #[serde(default)]
    is_locked: bool,
    #[serde(default)]
    is_question: bool,
    #[serde(default)]
    is_paused: bool,
    pause: Option<f64>,
}

#[derive(Deserialize)]
struct Mora {
    text: String,
    consonant: Option<String>,
    vowel: String,
    length: f64,
    log_f0: Option<f64>,
}

impl Prosody {
    /// Nothing if it is turned off or about another text.
    pub(crate) fn of(row: &Row) -> Option<Self> {
        let line: Line = serde_json::from_str(ext_of(&row.ext, NAMESPACE)?).ok()?;
        let prosody = line.prosody.filter(|_| !line.is_off)?;
        let has_moras = prosody
            .phrases
            .iter()
            .any(|phrase| !phrase.moras.is_empty());
        (prosody.text == row.text && has_moras).then_some(prosody)
    }

    pub(crate) fn id(&self) -> &str {
        &self.id
    }

    /// The body of `POST /mora_data`, which fills in the pitches and lengths of the engine.
    pub(crate) fn reading(&self) -> String {
        let phrases = self.phrases.iter().map(|phrase| {
            let moras = phrase.moras.iter().map(|mora| {
                json!({
                    "text": mora.text,
                    "consonant": mora.consonant,
                    "consonant_length": mora.consonant.as_ref().map(|_| 0.0),
                    "vowel": mora.vowel,
                    "vowel_length": 0.0,
                    "pitch": 0.0,
                })
            });
            json!({
                "moras": moras.collect::<Vec<_>>(),
                "accent": phrase.accent,
                "pause_mora": phrase.is_paused.then(|| silence(0.0)),
                "is_interrogative": phrase.is_question,
            })
        });
        Value::from(phrases.collect::<Vec<_>>()).to_string()
    }

    /// Puts the prosody into the answer to `reading`. Nothing if the answer has other moras.
    pub(crate) fn apply(&self, mut phrases: Value) -> Option<Value> {
        let answered = phrases.as_array_mut()?;
        let counts = answered.iter().map(|phrase| moras_of(phrase).map(Vec::len));
        let expected = self.phrases.iter().map(|phrase| Some(phrase.moras.len()));
        if !counts.eq(expected) {
            return None;
        }
        let engine = answered.iter().filter_map(moras_of).flatten();
        let engine: Vec<f64> = engine
            .map(|mora| mora["pitch"].as_f64())
            .collect::<Option<_>>()?;
        let mut pitches = self.pitches(&engine).into_iter();
        let last = answered.len() - 1;
        for (index, (phrase, wanted)) in answered.iter_mut().zip(&self.phrases).enumerate() {
            let moras = phrase.get_mut("moras")?.as_array_mut()?;
            for (mora, wanted) in moras.iter_mut().zip(&wanted.moras) {
                stretch(mora, clamp(wanted.length, MORA_SECONDS))?;
                mora["pitch"] = rounded(pitches.next()?).into();
            }
            // Silence at the end belongs to the whole sound and not to the line.
            if let Some(seconds) = wanted.pause.filter(|_| index != last) {
                let seconds = clamp(seconds, PAUSE_SECONDS);
                match phrase
                    .get_mut("pause_mora")
                    .filter(|pause| pause.is_object())
                {
                    Some(pause) => pause["vowel_length"] = seconds.into(),
                    None => phrase["pause_mora"] = silence(seconds),
                }
            }
        }
        Some(phrases)
    }

    /// One pitch for each of those of the engine, which stays without a voice where it has none.
    /// Where only the cloud has no voice, the pitch of the engine moves along with its neighbors.
    fn pitches(&self, engine: &[f64]) -> Vec<f64> {
        let moras = self.phrases.iter().flat_map(|phrase| &phrase.moras);
        let mut wanted: Vec<_> = moras.map(|mora| mora.log_f0).collect();
        let mut end = 0;
        for phrase in &self.phrases {
            let start = end;
            end += phrase.moras.len();
            if phrase.is_locked {
                self.lock(&mut wanted, engine, start..end);
            }
        }
        let voiced = |(engine, wanted): (&f64, &Option<f64>)| {
            wanted.filter(|_| *engine > 0.0).map(|it| (*engine, it))
        };
        let both: Vec<_> = engine.iter().zip(&wanted).filter_map(voiced).collect();
        let base = mean(both.iter().map(|(engine, _)| *engine));
        let level = mean(both.iter().map(|(_, wanted)| *wanted));
        let (Some(base), Some(level)) = (base, level) else {
            return engine.to_vec();
        };
        let raised = self.level.map_or(0.0, |usual| level - usual);
        let shift = base - level + MAX_SHIFT * (raised / MAX_SHIFT).tanh();
        let fit = |pitch: f64| pitch.clamp(MIN_PITCH, MAX_PITCH);
        let moved = |(engine, wanted): (&f64, &Option<f64>)| {
            let wanted = wanted.filter(|_| *engine > 0.0)?;
            Some(fit(wanted + shift) - engine)
        };
        let moved: Vec<_> = engine.iter().zip(&wanted).map(moved).collect();
        let pitch = |(at, engine): (usize, &f64)| match between(&moved, at) {
            Some(moved) if *engine > 0.0 => fit(engine + moved),
            _ => *engine,
        };
        engine.iter().enumerate().map(pitch).collect()
    }

    /// Gives a phrase the shape that the engine has for its accent, as high and as wide as the prosody is.
    fn lock(&self, wanted: &mut [Option<f64>], engine: &[f64], phrase: Range<usize>) {
        let measured = self.phrases.iter().flat_map(|phrase| &phrase.moras);
        let measured = deviation(measured.filter_map(|mora| mora.log_f0));
        let voiced = engine
            .iter()
            .map(|pitch| Some(*pitch).filter(|pitch| *pitch > 0.0));
        let voiced: Vec<_> = voiced.collect();
        let own = deviation(voiced.iter().copied().flatten());
        let (Some(measured), Some(own)) = (measured, own) else {
            return;
        };
        if own < FLAT {
            return;
        }
        let places: Vec<_> = phrase.filter(|at| wanted[*at].is_some()).collect();
        let shape = places.iter().filter_map(|at| between(&voiced, *at));
        let shape: Vec<_> = shape.collect();
        let level = mean(places.iter().filter_map(|at| wanted[*at]));
        let (Some(level), Some(center)) = (level, mean(shape.iter().copied())) else {
            return;
        };
        for (at, pitch) in places.into_iter().zip(shape) {
            wanted[at] = Some(level + (pitch - center) * measured / own);
        }
    }
}

/// The value at a place, or on the line between its nearest neighbors where there is none.
fn between(values: &[Option<f64>], at: usize) -> Option<f64> {
    let known = |place: usize| Some((place, values[place]?));
    let before = (0..=at).rev().find_map(known);
    let after = (at..values.len()).find_map(known);
    match (before, after) {
        (Some((start, low)), Some((end, high))) if start < end => {
            Some(low + (high - low) * (at - start) as f64 / (end - start) as f64)
        }
        (Some((_, value)), _) | (None, Some((_, value))) => Some(value),
        (None, None) => None,
    }
}

/// Keeps the parts that the consonant and the vowel have in the engine.
fn stretch(mora: &mut Value, seconds: f64) -> Option<()> {
    let vowel = mora["vowel_length"].as_f64()?;
    let consonant = mora["consonant_length"].as_f64().unwrap_or_default();
    let whole = consonant + vowel;
    let share = if whole > 0.0 { consonant / whole } else { 0.0 };
    if mora["consonant_length"].is_number() {
        mora["consonant_length"] = rounded(seconds * share).into();
    }
    mora["vowel_length"] = rounded(seconds * (1.0 - share)).into();
    Some(())
}

fn silence(seconds: f64) -> Value {
    json!({
        "text": "、",
        "consonant": null,
        "consonant_length": null,
        "vowel": "pau",
        "vowel_length": seconds,
        "pitch": 0.0,
    })
}

fn moras_of(phrase: &Value) -> Option<&Vec<Value>> {
    let moras = phrase["moras"].as_array()?;
    moras.iter().all(Value::is_object).then_some(moras)
}

fn mean(values: impl Iterator<Item = f64>) -> Option<f64> {
    let (sum, count) = values.fold((0.0, 0), |(sum, count), value| (sum + value, count + 1));
    (count > 0).then(|| sum / f64::from(count))
}

fn deviation(values: impl Iterator<Item = f64>) -> Option<f64> {
    let values: Vec<_> = values.collect();
    let center = mean(values.iter().copied())?;
    let squares = values.iter().map(|value| (value - center).powi(2));
    mean(squares).map(f64::sqrt)
}

fn clamp(seconds: f64, (min, max): (f64, f64)) -> f64 {
    seconds.clamp(min, max)
}

/// Finer than anybody hears, and much shorter in the script.
fn rounded(value: f64) -> f64 {
    (value * 100_000.0).round() / 100_000.0
}

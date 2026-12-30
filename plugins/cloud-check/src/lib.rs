mod reading;

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::json;
use viiiv_plugin::{
    Action, Capability, CheckCall, CheckRows, CheckedRows, CloudCall, Context, Direction, Event,
    Guest, Job, Manifest, Note, Request, Row, RowKind, RowNotes, Script, Shortcut, Skipped,
    Subject, Surface, Task, Tier, UiKind, UiNode, View, When, button, node,
};

use reading::{NAMESPACE as VOICEVOX, reading_of};

const ID: &str = "viiiv.cloud-check";
const NAMESPACE: &str = "cloud-check";
const TYPO_PATH: &str = "/v1/typo/check";
const READING_PATH: &str = "/v1/reading/check";
const PROTOCOL_VERSION: u32 = 1;
/// The limits of the cloud, in UTF-16 because that is never less than what it counts.
const MAX_TEXT_UNITS: usize = 500;
const MAX_READING_UNITS: usize = 1_500;
const MAX_MESSAGE_CHARS: usize = 300;

const TOO_LONG: &str = "longer than 500 characters";
const READING_TOO_LONG: &str = "reading longer than 1,500 characters";
const NO_READING: &str = "no reading from VOICEVOX yet";
const NOT_ANSWERED: &str = "not answered by the viiiv Cloud";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Kind {
    Typos,
    Readings,
}

/// What a button or a shortcut starts.
#[derive(Clone, Copy)]
struct Start {
    kind: Kind,
    is_line: bool,
}

const STARTS: [(&str, &str, Start); 4] = [
    (
        "check-typos",
        "Check typos",
        Start {
            kind: Kind::Typos,
            is_line: false,
        },
    ),
    (
        "check-readings",
        "Check readings",
        Start {
            kind: Kind::Readings,
            is_line: false,
        },
    ),
    (
        "check-typos-line",
        "Check typos in this line",
        Start {
            kind: Kind::Typos,
            is_line: true,
        },
    ),
    (
        "check-readings-line",
        "Check the reading of this line",
        Start {
            kind: Kind::Readings,
            is_line: true,
        },
    ),
];

impl Kind {
    fn category(self) -> &'static str {
        match self {
            Self::Typos => "Typos",
            Self::Readings => "Readings",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Typos => "Checking typos",
            Self::Readings => "Checking readings",
        }
    }

    fn path(self) -> &'static str {
        match self {
            Self::Typos => TYPO_PATH,
            Self::Readings => READING_PATH,
        }
    }

    /// What the cloud needs to know about the row, or why it cannot check it.
    fn item(self, row: &Row) -> Result<serde_json::Value, &'static str> {
        if units(&row.text) > MAX_TEXT_UNITS {
            return Err(TOO_LONG);
        }
        let id = row.id.to_string();
        match self {
            Self::Typos => Ok(json!({ "id": id, "text": row.text })),
            Self::Readings => {
                let reading = reading_of(row).ok_or(NO_READING)?;
                if units(&reading) > MAX_READING_UNITS {
                    return Err(READING_TOO_LONG);
                }
                Ok(json!({ "id": id, "text": row.text, "reading": reading }))
            }
        }
    }
}

fn units(text: &str) -> usize {
    text.encode_utf16().count()
}

struct CloudCheck;

impl Guest for CloudCheck {
    fn describe() -> Manifest {
        let shortcut = |(name, title, Start { kind, is_line }): (&str, &str, Start)| Shortcut {
            name: name.into(),
            title: title.into(),
            description: None,
            keys: match (kind, is_line) {
                (Kind::Typos, false) => Some("Mod+Shift+T".into()),
                (Kind::Readings, false) => Some("Mod+Shift+Y".into()),
                (_, true) => None,
            },
            when: if is_line { When::Line } else { When::Script },
            surface: Surface::ReviewPanel,
            action: name.into(),
        };
        Manifest {
            id: ID.into(),
            version: env!("CARGO_PKG_VERSION").into(),
            tier: Tier::Official,
            namespace: NAMESPACE.into(),
            surfaces: vec![Surface::ReviewPanel],
            capabilities: vec![
                Capability::CallCloud(vec![TYPO_PATH.into(), READING_PATH.into()]),
                Capability::ReadExt(VOICEVOX.into()),
            ],
            shortcuts: STARTS.map(shortcut).into(),
        }
    }

    fn render(view: View, _context: Context) -> Vec<UiNode> {
        let mut nodes = vec![node("root", None, UiKind::Stack(Direction::Row))];
        if let Subject::Script(script) = view.subject {
            let has_line = selected(&script).is_some();
            let starts = STARTS
                .iter()
                .filter(|(.., start)| has_line || !start.is_line);
            nodes.extend(starts.map(|(name, label, _)| button(name, "root", label)));
        }
        nodes
    }

    fn update(event: Event, _context: Context) -> Result<Vec<Request>, String> {
        match event {
            Event::Action(action) => start(action),
            Event::Check(rows) => ask(&rows),
            Event::Checked(rows) => keep(rows),
            Event::SlotChanged(_) | Event::Rows(_) | Event::JobFinished(_) | Event::Export(_) => {
                Ok(Vec::new())
            }
        }
    }
}

fn selected(script: &Script) -> Option<&Row> {
    let mut rows = script.rows.iter();
    rows.find(|row| Some(row.id) == script.selected && row.kind == RowKind::Line)
}

fn start(Action { view, action }: Action) -> Result<Vec<Request>, String> {
    let known = STARTS.iter().find(|(name, ..)| *name == action);
    let (Some((.., start)), Subject::Script(script)) = (known, view.subject) else {
        return Ok(Vec::new());
    };
    let Start { kind, is_line } = *start;
    let mut rows = Vec::new();
    if is_line {
        let row = selected(&script).ok_or("Choose a line first")?;
        if row.text.trim().is_empty() {
            return Err("This line is empty".into());
        }
        match kind.item(row) {
            Err(NO_READING) => {
                return Err("This line has no reading yet. Get it from VOICEVOX first".into());
            }
            Err(reason) => return Err(format!("This line can’t be checked: {reason}")),
            Ok(_) => rows.push(row.id),
        }
    }
    let options = serde_json::to_string(&kind).map_err(|error| error.to_string())?;
    Ok(vec![start_job(Task::Check(CheckCall {
        title: kind.title().into(),
        options,
        rows,
        max_rows: None,
    }))])
}

fn start_job(task: Task) -> Request {
    Request::StartJob(Job {
        id: "check".into(),
        row: None,
        task,
    })
}

fn kind_of(options: &str) -> Result<Kind, String> {
    serde_json::from_str(options).map_err(|_| "This check is not known".into())
}

fn ask(CheckRows { options, rows }: &CheckRows) -> Result<Vec<Request>, String> {
    let kind = kind_of(options)?;
    let mut items = Vec::with_capacity(rows.len());
    let mut skipped = Skips::default();
    for row in rows {
        match kind.item(row) {
            Ok(item) => items.push(item),
            Err(reason) => skipped.add(reason),
        }
    }
    let mut requests = skipped.requests();
    if !items.is_empty() {
        let body = json!({ "protocol_version": PROTOCOL_VERSION, "items": items });
        requests.push(start_job(Task::SendCloud(CloudCall {
            path: kind.path().into(),
            body: body.to_string(),
        })));
    }
    Ok(requests)
}

#[derive(Default)]
struct Skips(Vec<Skipped>);

impl Skips {
    fn add(&mut self, reason: &str) {
        match self.0.iter_mut().find(|skipped| skipped.reason == reason) {
            Some(skipped) => skipped.count += 1,
            None => self.0.push(Skipped {
                count: 1,
                reason: reason.into(),
            }),
        }
    }

    fn requests(self) -> Vec<Request> {
        self.0.into_iter().map(Request::Skip).collect()
    }
}

#[derive(Deserialize)]
struct Answer {
    items: Vec<Item>,
}

#[derive(Deserialize)]
struct Item {
    id: String,
    #[serde(flatten)]
    result: ItemResult,
}

#[derive(Deserialize)]
#[serde(tag = "status", rename_all = "kebab-case")]
enum ItemResult {
    Ok {
        level: String,
        suggestions: Vec<Suggestion>,
    },
    #[serde(other)]
    Error,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Suggestion {
    Reading {
        start: u32,
        end: u32,
        surface: String,
        reading: String,
        reason: Option<String>,
    },
    Typo {
        original: String,
        suggestion: String,
        start: Option<u32>,
        end: Option<u32>,
        reason: Option<String>,
    },
}

fn keep(checked: CheckedRows) -> Result<Vec<Request>, String> {
    let CheckedRows {
        options,
        rows,
        output,
    } = checked;
    let kind = kind_of(&options)?;
    let output = output.map_err(|code| explain(&code))?;
    let answer: Answer =
        serde_json::from_str(&output).map_err(|_| explain("unexpected_response"))?;
    let answers = answer.items.into_iter().map(|item| (item.id, item.result));
    let mut answers: HashMap<_, _> = answers.collect();
    let mut requests = Vec::with_capacity(rows.len());
    let mut skipped = Skips::default();
    for row in rows.iter().filter(|row| kind.item(row).is_ok()) {
        let Some(ItemResult::Ok { level, suggestions }) = answers.remove(&row.id.to_string())
        else {
            skipped.add(NOT_ANSWERED);
            continue;
        };
        let found = suggestions.into_iter();
        let mut notes: Vec<_> = found.filter_map(|it| note(&row.text, it)).collect();
        if notes.is_empty() && level != "none" {
            notes.push(Note {
                start: 0,
                end: 0,
                message: match kind {
                    Kind::Typos => "This line may have a typo".into(),
                    Kind::Readings => "This line may be misread".into(),
                },
                replacement: None,
            });
        }
        requests.push(Request::WriteNotes(RowNotes {
            row: row.id,
            category: kind.category().into(),
            notes,
        }));
    }
    requests.extend(skipped.requests());
    Ok(requests)
}

/// Nothing if the cloud means another text.
fn note(text: &str, suggestion: Suggestion) -> Option<Note> {
    match suggestion {
        Suggestion::Reading {
            start,
            end,
            surface,
            reading,
            reason,
        } => is_at(text, &surface, start, end).then(|| Note {
            start,
            end,
            message: message(&format!("Read as {reading}"), reason),
            replacement: Some(reading),
        }),
        Suggestion::Typo {
            original,
            suggestion,
            start,
            end,
            reason,
        } => {
            let told = start.zip(end);
            let told = told.filter(|(start, end)| is_at(text, &original, *start, *end));
            match (told.or_else(|| only_place(text, &original)), reason) {
                (Some((start, end)), reason) => Some(Note {
                    start,
                    end,
                    message: message("Possible typo", reason),
                    replacement: Some(suggestion),
                }),
                // Nobody knows which of several places is meant, so a person has to look.
                (None, reason) => text.contains(&original).then(|| Note {
                    start: 0,
                    end: 0,
                    message: message(&format!("“{original}” may be “{suggestion}”"), reason),
                    replacement: None,
                }),
            }
        }
    }
}

fn is_at(text: &str, part: &str, start: u32, end: u32) -> bool {
    let length = end.checked_sub(start).map(|length| length as usize);
    let there = text.encode_utf16().skip(start as usize);
    let part_units: Vec<_> = part.encode_utf16().collect();
    length == Some(part_units.len()) && there.take(part_units.len()).eq(part_units)
}

/// Where `part` is in UTF-16, unless it is there twice.
fn only_place(text: &str, part: &str) -> Option<(u32, u32)> {
    let at = text.find(part)?;
    let next = at + part.chars().next()?.len_utf8();
    if text[next..].contains(part) {
        return None;
    }
    let start = units(&text[..at]) as u32;
    Some((start, start + units(part) as u32))
}

fn message(what: &str, reason: Option<String>) -> String {
    let reason = reason.unwrap_or_default();
    let words: Vec<_> = reason.split_whitespace().collect();
    let all = if words.is_empty() {
        what.to_owned()
    } else {
        format!("{what}: {}", words.join(" "))
    };
    all.chars().take(MAX_MESSAGE_CHARS).collect()
}

/// The code comes from the Host or the cloud.
fn explain(code: &str) -> String {
    match code {
        "signed_out" | "session_ended" | "unauthorized" => {
            "Sign in to viiiv to use this check".into()
        }
        "subscription_required" => "This check needs the Pro plan".into(),
        "rate_limit_exceeded" | "rate_limited" => {
            "This account has reached its limit. Try again later".into()
        }
        "offline" => "Can’t reach the viiiv Cloud. Check your connection, then try again".into(),
        "ai_not_configured" => {
            "The viiiv Cloud can’t check texts right now. Try again later".into()
        }
        code => format!("The viiiv Cloud could not check this ({code}). Try again later"),
    }
}

viiiv_plugin::export!(CloudCheck);

#[cfg(test)]
mod tests;

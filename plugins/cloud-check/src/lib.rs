mod reading;
mod texts;

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::json;
use viiiv_plugin::{
    Action, Capability, CheckCall, CheckRows, CheckedRows, CloudCall, Context, Direction, Event,
    Guest, Job, Manifest, Note, Request, Row, RowKind, RowNotes, Script, Shortcut, Skipped,
    Subject, Surface, Task, Text, Tier, UiKind, UiNode, View, When, button, node, unreadable,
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

type Title = fn() -> Text;

const STARTS: [(&str, Title, Start); 4] = [
    (
        "check-typos",
        texts::check_typos,
        Start {
            kind: Kind::Typos,
            is_line: false,
        },
    ),
    (
        "check-readings",
        texts::check_readings,
        Start {
            kind: Kind::Readings,
            is_line: false,
        },
    ),
    (
        "check-typos-line",
        texts::check_typos_line,
        Start {
            kind: Kind::Typos,
            is_line: true,
        },
    ),
    (
        "check-readings-line",
        texts::check_reading_line,
        Start {
            kind: Kind::Readings,
            is_line: true,
        },
    ),
];

impl Kind {
    fn category(self) -> Text {
        match self {
            Self::Typos => texts::typos(),
            Self::Readings => texts::readings(),
        }
    }

    fn title(self) -> Text {
        match self {
            Self::Typos => texts::checking_typos(),
            Self::Readings => texts::checking_readings(),
        }
    }

    fn path(self) -> &'static str {
        match self {
            Self::Typos => TYPO_PATH,
            Self::Readings => READING_PATH,
        }
    }

    /// What the cloud needs to know about the row, or why it cannot check it.
    fn item(self, row: &Row) -> Result<serde_json::Value, Obstacle> {
        if units(&row.text) > MAX_TEXT_UNITS {
            return Err(Obstacle::TooLong);
        }
        let id = row.id.to_string();
        match self {
            Self::Typos => Ok(json!({ "id": id, "text": row.text })),
            Self::Readings => {
                let reading = reading_of(row).ok_or(Obstacle::NoReading)?;
                if units(&reading) > MAX_READING_UNITS {
                    return Err(Obstacle::ReadingTooLong);
                }
                Ok(json!({ "id": id, "text": row.text, "reading": reading }))
            }
        }
    }
}

/// Why a line cannot be checked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Obstacle {
    TooLong,
    ReadingTooLong,
    NoReading,
    NotAnswered,
}

impl From<Obstacle> for Text {
    fn from(obstacle: Obstacle) -> Self {
        match obstacle {
            Obstacle::TooLong => texts::too_long(),
            Obstacle::ReadingTooLong => texts::reading_too_long(),
            Obstacle::NoReading => texts::no_reading(),
            Obstacle::NotAnswered => texts::not_answered(),
        }
    }
}

fn units(text: &str) -> usize {
    text.encode_utf16().count()
}

struct CloudCheck;

impl Guest for CloudCheck {
    fn describe() -> Manifest {
        let shortcut =
            |(name, title, Start { kind, is_line }): (&str, fn() -> Text, Start)| Shortcut {
                name: name.into(),
                title: title(),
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
            nodes.extend(starts.map(|(name, label, _)| button(name, "root", label())));
        }
        nodes
    }

    fn update(event: Event, _context: Context) -> Result<Vec<Request>, Text> {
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

fn start(Action { view, action }: Action) -> Result<Vec<Request>, Text> {
    let known = STARTS.iter().find(|(name, ..)| *name == action);
    let (Some((.., start)), Subject::Script(script)) = (known, view.subject) else {
        return Ok(Vec::new());
    };
    let Start { kind, is_line } = *start;
    let mut rows = Vec::new();
    if is_line {
        let row = selected(&script).ok_or_else(texts::choose_line)?;
        if row.text.trim().is_empty() {
            return Err(texts::empty_line());
        }
        match kind.item(row) {
            Err(Obstacle::NoReading) => return Err(texts::get_reading()),
            Err(reason) => return Err(texts::cannot_check(&reason.into())),
            Ok(_) => rows.push(row.id),
        }
    }
    let options = serde_json::to_string(&kind).map_err(unreadable)?;
    Ok(vec![start_job(Task::Check(CheckCall {
        title: kind.title(),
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

fn kind_of(options: &str) -> Result<Kind, Text> {
    serde_json::from_str(options).map_err(|_| texts::unknown_check())
}

fn ask(CheckRows { options, rows }: &CheckRows) -> Result<Vec<Request>, Text> {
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
struct Skips(Vec<(Obstacle, u32)>);

impl Skips {
    fn add(&mut self, reason: Obstacle) {
        match self.0.iter_mut().find(|(known, _)| *known == reason) {
            Some((_, count)) => *count += 1,
            None => self.0.push((reason, 1)),
        }
    }

    fn requests(self) -> Vec<Request> {
        let skipped = self.0.into_iter().map(|(reason, count)| Skipped {
            count,
            reason: reason.into(),
        });
        skipped.map(Request::Skip).collect()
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

fn keep(checked: CheckedRows) -> Result<Vec<Request>, Text> {
    let CheckedRows {
        options,
        rows,
        output,
    } = checked;
    let kind = kind_of(&options)?;
    let output = output.map_err(|code| explain(code.get("en")))?;
    let answer: Answer =
        serde_json::from_str(&output).map_err(|_| explain("unexpected_response"))?;
    let answers = answer.items.into_iter().map(|item| (item.id, item.result));
    let mut answers: HashMap<_, _> = answers.collect();
    let mut requests = Vec::with_capacity(rows.len());
    let mut skipped = Skips::default();
    for row in rows.iter().filter(|row| kind.item(row).is_ok()) {
        let Some(ItemResult::Ok { level, suggestions }) = answers.remove(&row.id.to_string())
        else {
            skipped.add(Obstacle::NotAnswered);
            continue;
        };
        let found = suggestions.into_iter();
        let mut notes: Vec<_> = found.filter_map(|it| note(&row.text, it)).collect();
        if notes.is_empty() && level != "none" {
            notes.push(Note {
                start: 0,
                end: 0,
                message: match kind {
                    Kind::Typos => texts::may_have_typo(),
                    Kind::Readings => texts::may_be_misread(),
                },
                replacement: None,
            });
        }
        requests.push(Request::WriteNotes(RowNotes {
            row: row.id,
            category: kind.category(),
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
            message: message(&texts::read_as(&reading), reason),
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
                    message: message(&texts::possible_typo(), reason),
                    replacement: Some(suggestion),
                }),
                // Nobody knows which of several places is meant, so a person has to look.
                (None, reason) => text.contains(&original).then(|| Note {
                    start: 0,
                    end: 0,
                    message: message(&texts::may_be(&original, &suggestion), reason),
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

fn message(what: &Text, reason: Option<String>) -> Text {
    let reason = reason.unwrap_or_default();
    let words: Vec<_> = reason.split_whitespace().collect();
    if words.is_empty() {
        return what.clone();
    }
    texts::with_reason(what, &words.join(" "))
}

/// The code comes from the Host or the cloud.
fn explain(code: &str) -> Text {
    match code {
        "signed_out" | "session_ended" | "unauthorized" => texts::sign_in(),
        "subscription_required" => texts::needs_pro(),
        "rate_limit_exceeded" | "rate_limited" => texts::limit_reached(),
        "offline" => texts::offline(),
        "ai_not_configured" => texts::unavailable(),
        code => texts::failed(code),
    }
}

viiiv_plugin::export!(CloudCheck);

#[cfg(test)]
mod tests;

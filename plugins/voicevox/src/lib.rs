mod prosody;
mod speakers;
mod voice;

use serde_json::Value;
use viiiv_plugin::{
    Audio, Canvas, Capability, Choice, Context, Direction, Endpoint, Event, Ext, ExtWrite, Guest,
    HttpCall, Job, JobResult, Manifest, Method, Request, Route, Row, RowKind, Select, Shortcut,
    SlotChange, SlotValue, Subject, Surface, Switch, Task, Tier, UiKind, UiNode, View, When,
    button, node,
};

use prosody::{NAMESPACE as PROSODY_NAMESPACE, Prosody};
use speakers::{Speaker, styles, voices};
use voice::{
    ID, MAX_PITCH, MIN_PITCH, NAMESPACE, Reading, SPEAKER_NAMESPACE, Setup, Voice, is_query,
};

const ENGINE: &str = "engine";
const DEFAULT_ORIGIN: &str = "http://127.0.0.1:50021";

const LIST_SPEAKERS: &str = "speakers";
const READ: &str = "read";
const SYNTHESIZE: &str = "synthesize";
/// The reading of a line that is synthesized as soon as it is there.
const READ_TO_SYNTHESIZE: &str = "read-to-synthesize";
/// The reading of the engine in the way of the prosody.
const GUIDE: &str = "guide";
const GUIDE_TO_SYNTHESIZE: &str = "guide-to-synthesize";
const RESET: &str = "reset";
const STYLE: &str = "style";
const PITCH: &str = "pitch";
const USE_PROSODY: &str = "use-prosody";
const NOT_READ: &str = "Get the reading first";
const NOT_GUIDED: &str = "The answer of VOICEVOX Engine does not fit the prosody. Extract the prosody again, or turn it off";
/// Never made, so the line counts as one whose voice is missing.
const UNREAD: &str = "unread";

/// Together within the limit of a tree.
const MAX_BARS: usize = 1_000;
const MAX_STYLES: usize = 998;

struct Voicevox;

impl Guest for Voicevox {
    fn describe() -> Manifest {
        let routes = vec![
            route(Method::Get, "/speakers"),
            route(Method::Post, "/audio_query"),
            route(Method::Post, "/mora_data"),
            route(Method::Post, "/synthesis"),
        ];
        Manifest {
            id: ID.into(),
            version: env!("CARGO_PKG_VERSION").into(),
            tier: Tier::Official,
            namespace: NAMESPACE.into(),
            surfaces: vec![
                Surface::SpeakerPicker,
                Surface::SettingsPage,
                Surface::LineRow,
                Surface::Inspector,
            ],
            capabilities: vec![
                Capability::ReadExt(SPEAKER_NAMESPACE.into()),
                Capability::ReadExt(PROSODY_NAMESPACE.into()),
                Capability::ConnectHttp(Endpoint {
                    name: ENGINE.into(),
                    origin: DEFAULT_ORIGIN.into(),
                    routes,
                }),
            ],
            shortcuts: vec![
                shortcut("get-reading", "Get reading", READ, Some("Mod+Shift+R")),
                shortcut("make-voice", "Make voice", SYNTHESIZE, Some("Mod+Shift+P")),
                shortcut("reset-intonation", "Reset intonation", RESET, None),
            ],
        }
    }

    fn render(view: View, context: Context) -> Vec<UiNode> {
        let mut nodes = vec![node("root", None, UiKind::Stack(Direction::Column))];
        // Asked about every line, so it reads no list of speakers.
        if let (Surface::LineRow, Subject::Row(row)) = (view.surface, &view.subject) {
            nodes.extend(mark(row, &context.settings));
            return nodes;
        }
        if view.surface == Surface::SettingsPage {
            nodes.push(set_up(&context.settings));
            return nodes;
        }
        let speakers = context.data.and_then(|data| Speaker::parse(&data).ok());
        let list_label = if speakers.is_some() {
            "Refresh voices"
        } else {
            "Load voices"
        };
        let row = match view.subject {
            Subject::Row(row) => row,
            Subject::Script(_) => {
                let mut voices = voices(&speakers.unwrap_or_default());
                voices.truncate(MAX_STYLES);
                nodes.extend(voices.into_iter().map(|(id, label)| {
                    node(&format!("voice:{id}"), Some("root"), UiKind::Text(label))
                }));
                nodes.push(button(LIST_SPEAKERS, "root", list_label));
                return nodes;
            }
            Subject::None => return nodes,
        };
        if row.kind == RowKind::Section {
            return nodes;
        }
        nodes.push(node("voice", Some("root"), UiKind::Stack(Direction::Row)));
        let voice = Voice::of(&row, &context.settings);
        if speakers.is_some() || voice.is_some() {
            let style = voice.as_ref().map(Voice::style);
            let select = select(&speakers.unwrap_or_default(), style);
            nodes.push(node(STYLE, Some("voice"), select));
        }
        nodes.push(button(LIST_SPEAKERS, "voice", list_label));

        let Some(voice) = voice.filter(|_| !row.text.trim().is_empty()) else {
            return nodes;
        };
        if voice.is_outdated(&row.text) {
            let note = "The text or the voice has changed. Get the reading again";
            nodes.push(node("outdated", Some("root"), UiKind::Text(note.into())));
        }
        if Prosody::of(&row).is_some() {
            let note = match voice.current(&row.text) {
                _ if voice.prosody().is_none() => {
                    "The prosody from the viiiv Cloud is turned off in the script settings"
                }
                Some(_) => {
                    "Speaks with the prosody from the viiiv Cloud. The script settings can turn it off"
                }
                None => "The prosody from the viiiv Cloud is not in the voice yet",
            };
            nodes.push(node("prosody", Some("root"), UiKind::Text(note.into())));
        }
        match voice.current(&row.text) {
            Some(reading) => nodes.extend(show(reading)),
            None => nodes.push(button(READ, "root", "Get reading")),
        }
        nodes
    }

    fn update(event: Event, context: Context) -> Result<Vec<Request>, String> {
        match event {
            Event::Action(event) if event.action == LIST_SPEAKERS => Ok(vec![list_speakers()]),
            Event::Action(event) => {
                let row = &row(event.view)?;
                let voice = Voice::of(row, &context.settings).ok_or("Choose a voice")?;
                match event.action.as_str() {
                    READ => Ok(vec![read(READ, row, voice.style())]),
                    SYNTHESIZE => Ok(vec![match voice.current(&row.text) {
                        Some(reading) => synthesize(row, reading),
                        None if row.text.trim().is_empty() => return Err("Write a text".into()),
                        None if let Some(prosody) = voice.prosody()
                            && voice.unguided(&row.text).is_some() =>
                        {
                            guide(GUIDE_TO_SYNTHESIZE, row, voice.style(), prosody)
                        }
                        None => read(READ_TO_SYNTHESIZE, row, voice.style()),
                    }]),
                    RESET => adjust(row, voice, |reading| {
                        reading.reset();
                        Ok(())
                    }),
                    action => Err(format!("unknown action: {action}")),
                }
            }
            Event::SlotChanged(SlotChange { slot, value, .. }) if slot == USE_PROSODY => {
                let mut setup = Setup::of(&context.settings);
                setup.ignores_prosody = matches!(value, SlotValue::Boolean(false));
                write_setup(&setup)
            }
            Event::SlotChanged(SlotChange { view, slot, value }) => {
                let row = &row(view)?;
                match slot.as_str() {
                    STYLE => assign(row, &value),
                    PITCH => {
                        let voice = Voice::of(row, &context.settings).ok_or("Choose a voice")?;
                        adjust(row, voice, |reading| edit(reading, &value))
                    }
                    slot => Err(format!("unknown input: {slot}")),
                }
            }
            Event::JobFinished(result) => finish(result, &context.settings),
            Event::Rows(_) | Event::Export(_) | Event::Check(_) | Event::Checked(_) => {
                Ok(Vec::new())
            }
        }
    }
}

fn set_up(settings: &[Ext]) -> UiNode {
    let switch = UiKind::Switch(Switch {
        slot: USE_PROSODY.into(),
        label: "Use the prosody from the viiiv Cloud".into(),
        value: !Setup::of(settings).ignores_prosody,
    });
    node(USE_PROSODY, Some("root"), switch)
}

fn write_setup(setup: &Setup) -> Result<Vec<Request>, String> {
    let value = serde_json::to_string(setup).map_err(|error| error.to_string())?;
    let value = Some(value);
    Ok(vec![Request::WriteExt(ExtWrite { row: None, value })])
}

fn row(view: View) -> Result<Row, String> {
    match view.subject {
        Subject::Row(row) => Ok(row),
        Subject::Script(_) | Subject::None => Err("Select a line first".into()),
    }
}

/// The voice of the line, once a speaker is chosen for it.
fn mark(row: &Row, settings: &[Ext]) -> Option<UiNode> {
    let is_silent = row.kind == RowKind::Section || row.text.trim().is_empty();
    let voice = Voice::of(row, settings).filter(|_| !is_silent)?;
    let reading = voice.current(&row.text);
    let audio = UiKind::Audio(Audio {
        label: "Play".into(),
        artifact: reading.map_or_else(|| UNREAD.into(), |reading| reading.artifact()),
        action: SYNTHESIZE.into(),
    });
    Some(node("audio", Some("root"), audio))
}

fn select(speakers: &[Speaker], style: Option<u32>) -> UiKind {
    let mut styles = styles(speakers);
    styles.truncate(MAX_STYLES);
    if let Some(style) = style.filter(|style| styles.iter().all(|(id, _)| id != style)) {
        styles.push((style, format!("Unknown voice ({style})")));
    }
    let option = |(id, label): (u32, String)| Choice {
        value: id.to_string(),
        label,
    };
    UiKind::Select(Select {
        slot: STYLE.into(),
        value: style.map(|style| style.to_string()),
        options: styles.into_iter().map(option).collect(),
    })
}

fn show(reading: &Reading) -> Vec<UiNode> {
    let first = |mut values: Vec<f64>| {
        values.truncate(MAX_BARS);
        values
    };
    let mut labels = reading.labels();
    let is_cut = labels.len() > MAX_BARS;
    labels.truncate(MAX_BARS);
    let mut nodes = Vec::new();
    if !labels.is_empty() {
        let canvas = UiKind::Canvas(Canvas {
            slot: PITCH.into(),
            values: first(reading.pitches()),
            fallback: first(reading.original()),
            labels,
            min: MIN_PITCH,
            max: MAX_PITCH,
        });
        nodes.push(node(PITCH, Some("root"), canvas));
    }
    if is_cut {
        let note = format!("Showing only the first {MAX_BARS} moras");
        nodes.push(node("cut", Some("root"), UiKind::Text(note)));
    }
    let audio = UiKind::Audio(Audio {
        label: "Play".into(),
        artifact: reading.artifact(),
        action: SYNTHESIZE.into(),
    });
    nodes.push(node(
        "controls",
        Some("root"),
        UiKind::Stack(Direction::Row),
    ));
    nodes.push(node("audio", Some("controls"), audio));
    if reading.is_edited() {
        nodes.push(button(RESET, "controls", "Reset intonation"));
    }
    nodes
}

fn assign(row: &Row, value: &SlotValue) -> Result<Vec<Request>, String> {
    let style = match value {
        SlotValue::Unset => return Ok(vec![write(row, None)?]),
        SlotValue::Text(style) => style.parse().ok(),
        _ => None,
    };
    let style = style.ok_or("This voice is not valid")?;
    let mut requests = vec![write(row, Some(&Voice::assign(row, style)))?];
    if !row.text.trim().is_empty() {
        requests.push(read(READ, row, style));
    }
    Ok(requests)
}

fn adjust(
    row: &Row,
    mut voice: Voice,
    change: impl FnOnce(&mut Reading) -> Result<(), String>,
) -> Result<Vec<Request>, String> {
    change(voice.current_mut(&row.text).ok_or(NOT_READ)?)?;
    Ok(vec![write(row, Some(&voice))?])
}

fn edit(reading: &mut Reading, value: &SlotValue) -> Result<(), String> {
    match value {
        SlotValue::Unset => reading.reset(),
        SlotValue::Numbers(values) if values.len() == reading.labels().len().min(MAX_BARS) => {
            reading.edit(values);
        }
        _ => return Err("The intonation does not fit the reading".into()),
    }
    Ok(())
}

fn finish(
    JobResult { id, row, output }: JobResult,
    settings: &[Ext],
) -> Result<Vec<Request>, String> {
    let output = output.map_err(|reason| format!("Can’t connect to VOICEVOX Engine: {reason}"))?;
    let unexpected = || "Can’t read the answer of VOICEVOX Engine".to_owned();
    match (id.as_str(), row) {
        (LIST_SPEAKERS, _) => {
            let speakers = Speaker::parse(&output).map_err(|_| unexpected())?;
            let data = serde_json::to_string(&speakers).map_err(|error| error.to_string())?;
            Ok(vec![Request::WriteData(Some(data))])
        }
        (READ | READ_TO_SYNTHESIZE, Some(row)) => {
            let query: Value = serde_json::from_str(&output).map_err(|_| unexpected())?;
            let voice = Voice::of(&row, settings).filter(|_| is_query(&query));
            let voice = voice.ok_or_else(unexpected)?.read(row.text.clone(), query);
            let is_wanted = id == READ_TO_SYNTHESIZE;
            let mut requests = vec![write(&row, Some(&voice))?];
            if let Some(prosody) = voice.prosody() {
                let id = if is_wanted {
                    GUIDE_TO_SYNTHESIZE
                } else {
                    GUIDE
                };
                requests.push(guide(id, &row, voice.style(), prosody));
            } else if is_wanted {
                let reading = voice.current(&row.text).ok_or_else(unexpected)?;
                requests.push(synthesize(&row, reading));
            }
            Ok(requests)
        }
        (GUIDE | GUIDE_TO_SYNTHESIZE, Some(row)) => {
            let phrases: Value = serde_json::from_str(&output).map_err(|_| unexpected())?;
            let voice = Voice::of(&row, settings).ok_or_else(unexpected)?;
            let voice = voice.guide(&row.text, phrases).ok_or(NOT_GUIDED)?;
            let mut requests = vec![write(&row, Some(&voice))?];
            if id == GUIDE_TO_SYNTHESIZE {
                let reading = voice.current(&row.text).ok_or(NOT_GUIDED)?;
                requests.push(synthesize(&row, reading));
            }
            Ok(requests)
        }
        _ => Ok(Vec::new()),
    }
}

fn list_speakers() -> Request {
    let call = HttpCall {
        endpoint: ENGINE.into(),
        route: route(Method::Get, "/speakers"),
        query: Vec::new(),
        body: None,
        save_as: None,
    };
    start(LIST_SPEAKERS, None, call)
}

fn read(id: &str, row: &Row, style: u32) -> Request {
    let call = HttpCall {
        endpoint: ENGINE.into(),
        route: route(Method::Post, "/audio_query"),
        query: vec![
            ("text".into(), row.text.clone()),
            ("speaker".into(), style.to_string()),
        ],
        body: None,
        save_as: None,
    };
    start(id, Some(row), call)
}

fn guide(id: &str, row: &Row, style: u32, prosody: &Prosody) -> Request {
    let call = HttpCall {
        endpoint: ENGINE.into(),
        route: route(Method::Post, "/mora_data"),
        query: vec![("speaker".into(), style.to_string())],
        body: Some(prosody.reading()),
        save_as: None,
    };
    start(id, Some(row), call)
}

fn synthesize(row: &Row, reading: &Reading) -> Request {
    let call = HttpCall {
        endpoint: ENGINE.into(),
        route: route(Method::Post, "/synthesis"),
        query: vec![("speaker".into(), reading.style().to_string())],
        body: Some(reading.query()),
        save_as: Some(reading.artifact()),
    };
    start(SYNTHESIZE, Some(row), call)
}

fn start(id: &str, row: Option<&Row>, call: HttpCall) -> Request {
    Request::StartJob(Job {
        id: id.into(),
        row: row.map(|row| row.id),
        task: Task::SendHttp(call),
    })
}

fn write(row: &Row, voice: Option<&Voice>) -> Result<Request, String> {
    let value = voice.map(serde_json::to_string).transpose();
    Ok(Request::WriteExt(ExtWrite {
        row: Some(row.id),
        value: value.map_err(|error| error.to_string())?,
    }))
}

fn route(method: Method, path: &str) -> Route {
    Route {
        method,
        path: path.into(),
    }
}

fn shortcut(name: &str, title: &str, action: &str, keys: Option<&str>) -> Shortcut {
    Shortcut {
        name: name.into(),
        title: title.into(),
        description: None,
        keys: keys.map(Into::into),
        when: When::Line,
        surface: Surface::Inspector,
        action: action.into(),
    }
}

viiiv_plugin::export!(Voicevox);

#[cfg(test)]
mod tests;

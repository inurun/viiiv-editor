mod speakers;
mod texts;
mod voice;

use serde::Serialize;
use viiiv_plugin::{
    Audio, Canvas, Capability, Choice, Context, Direction, Endpoint, Event, Ext, ExtWrite, Guest,
    HttpCall, Job, JobResult, Manifest, Method, OF_SPEAKER, Request, Route, Row, RowKind, Select,
    Shortcut, SlotChange, SlotValue, SpeakerVoice, Subject, Surface, Task, Text, Tier, UiKind,
    UiNode, View, When, button, is_spoken, node, of_speaker, speaker_voice, turn, unknown_action,
    unknown_input, unreadable,
};

use speakers::{Speaker, siblings, styles, voices};
use voice::{DIALS, ID, Line, NAMESPACE, Setup, StyleKey, Voice};

const ENGINE: &str = "engine";
const DEFAULT_ORIGIN: &str = "http://127.0.0.1:50032";
const SPEAKERS: &str = "/v1/speakers";
/// Without the pictures, which take many megabytes otherwise.
const SPEAKERS_WITHOUT_PICTURES: &str = "/v1/speakers_path_variant";
const PROSODY: &str = "/v1/estimate_prosody";
const SYNTHESIS: &str = "/v1/synthesis";

const LIST_SPEAKERS: &str = "speakers";
/// For a version of the app that does not have the list without pictures.
const LIST_WITH_PICTURES: &str = "speakers-with-pictures";
const NOT_FOUND: &str = "404";
const READ: &str = "read";
const SYNTHESIZE: &str = "synthesize";
const RESET_ACCENT: &str = "reset-accent";
const RESET_DIALS: &str = "reset-dials";
const STYLE: &str = "style";
const ACCENT: &str = "accent";

/// Together within the limit of a tree.
const MAX_BARS: usize = 1_000;
const MAX_STYLES: usize = 900;

struct Coeiroink;

impl Guest for Coeiroink {
    fn describe() -> Manifest {
        Manifest {
            id: ID.into(),
            version: env!("CARGO_PKG_VERSION").into(),
            tier: Tier::Official,
            namespace: NAMESPACE.into(),
            surfaces: vec![
                Surface::SpeakerPicker,
                Surface::SettingsPage,
                Surface::LineForm,
                Surface::LineRow,
                Surface::Inspector,
            ],
            capabilities: vec![
                Capability::ReadExt("speaker".into()),
                Capability::ConnectHttp(Endpoint {
                    name: ENGINE.into(),
                    origin: DEFAULT_ORIGIN.into(),
                    routes: vec![
                        route(Method::Get, SPEAKERS_WITHOUT_PICTURES),
                        route(Method::Get, SPEAKERS),
                        route(Method::Post, PROSODY),
                        route(Method::Post, SYNTHESIS),
                    ],
                    has_login: false,
                }),
            ],
            shortcuts: vec![
                shortcut("get-reading", texts::get_reading(), READ),
                shortcut("make-voice", texts::make_voice(), SYNTHESIZE),
                shortcut("reset-accent", texts::reset_accent(), RESET_ACCENT),
            ],
        }
    }

    fn render(view: View, context: Context) -> Vec<UiNode> {
        let mut nodes = vec![node("root", None, UiKind::Stack(Direction::Column))];
        let speakers = || {
            let data = context.data.as_deref();
            data.and_then(|data| Speaker::parse(data).ok())
        };
        match (view.surface, view.subject) {
            // Asked about every line, so it reads no list of speakers.
            (Surface::LineRow, Subject::Row(row)) => nodes.extend(mark(&row, &context.settings)),
            (Surface::LineForm, Subject::Row(row)) => {
                let speakers = speakers().unwrap_or_default();
                nodes.extend(choose_style(&row, &context.settings, &speakers));
            }
            (_, Subject::Row(row)) => nodes.extend(inspect(&row, &context.settings, speakers())),
            (Surface::SettingsPage, _) => nodes.extend(set_up(&Setup::of(&context.settings))),
            (_, Subject::Script(_)) => nodes.extend(pick(speakers())),
            (_, Subject::None) => {}
        }
        nodes
    }

    fn update(event: Event, context: Context) -> Result<Vec<Request>, Text> {
        let settings = &context.settings;
        match event {
            Event::Action(event) => match (event.action.as_str(), event.view.subject) {
                (LIST_SPEAKERS, _) => Ok(vec![list(LIST_SPEAKERS, SPEAKERS_WITHOUT_PICTURES)]),
                (RESET_DIALS, Subject::Script(_)) => {
                    let mut setup = Setup::of(settings);
                    setup.dials.clear();
                    write(None, &setup)
                }
                (action, Subject::Row(row)) => act(action, &row, settings),
                (_, Subject::Script(_) | Subject::None) => Err(texts::select_line()),
            },
            Event::SlotChanged(SlotChange { view, slot, value }) => match view.subject {
                Subject::Row(row) => change(&row, settings, &slot, &value),
                Subject::Script(_) => {
                    let mut setup = Setup::of(settings);
                    if turn(&DIALS, &slot, &value, &mut setup.dials)? {
                        return write(None, &setup);
                    }
                    Err(unknown_input(&slot))
                }
                Subject::None => Err(unknown_input(&slot)),
            },
            Event::JobFinished(result) => finish(result),
            Event::Rows(_) | Event::Export(_) | Event::Check(_) | Event::Checked(_) => {
                Ok(Vec::new())
            }
        }
    }
}

fn act(action: &str, row: &Row, settings: &[Ext]) -> Result<Vec<Request>, Text> {
    let mut voice = Voice::of(row, settings).ok_or_else(texts::choose_voice)?;
    match action {
        READ | SYNTHESIZE if !is_spoken(&row.text) => Err(texts::write_text()),
        READ => {
            let body = serde_json::json!({ "text": row.text }).to_string();
            Ok(vec![post(READ, row, PROSODY, body, None)])
        }
        SYNTHESIZE => {
            let artifact = Some(voice.artifact());
            Ok(vec![post(
                SYNTHESIZE,
                row,
                SYNTHESIS,
                voice.body(),
                artifact,
            )])
        }
        RESET_ACCENT => {
            voice.reset();
            write(Some(row), &voice.line)
        }
        RESET_DIALS => {
            voice.line.dials.clear();
            write(Some(row), &voice.line)
        }
        action => Err(unknown_action(action)),
    }
}

fn change(
    row: &Row,
    settings: &[Ext],
    slot: &str,
    value: &SlotValue,
) -> Result<Vec<Request>, Text> {
    let mut line = Line::of(row);
    if turn(&DIALS, slot, value, &mut line.dials)? {
        return write(Some(row), &line);
    }
    match slot {
        STYLE => {
            line.own = match value {
                SlotValue::Unset => None,
                SlotValue::Text(style) if style == OF_SPEAKER => None,
                SlotValue::Text(style) => {
                    let of_speaker = Voice::of(row, settings).and_then(|voice| voice.of_speaker);
                    let style = StyleKey::parse(style).ok_or_else(texts::bad_voice)?;
                    // It follows its speaker again.
                    Some(style).filter(|style| of_speaker.as_ref() != Some(style))
                }
                _ => return Err(texts::bad_voice()),
            };
            write(Some(row), &line)
        }
        ACCENT => {
            let mut voice = Voice::of(row, settings).ok_or_else(texts::choose_voice)?;
            let (labels, ..) = voice.accents().ok_or_else(texts::not_read)?;
            match value {
                SlotValue::Unset => voice.reset(),
                SlotValue::Numbers(values) if values.len() == labels.len().min(MAX_BARS) => {
                    voice.edit(values).ok_or_else(texts::not_read)?;
                }
                _ => return Err(texts::bad_accent()),
            }
            write(Some(row), &voice.line)
        }
        slot => Err(unknown_input(slot)),
    }
}

fn finish(JobResult { id, row, output }: JobResult) -> Result<Vec<Request>, Text> {
    let output = match output {
        Ok(output) => output,
        Err(reason) if id == LIST_SPEAKERS && reason.get("en").starts_with(NOT_FOUND) => {
            return Ok(vec![list(LIST_WITH_PICTURES, SPEAKERS)]);
        }
        Err(reason) if id == SYNTHESIZE => return Err(texts::not_made(&reason)),
        Err(reason) => return Err(texts::failed(&reason)),
    };
    match (id.as_str(), row) {
        (LIST_SPEAKERS | LIST_WITH_PICTURES, _) => {
            let speakers = Speaker::parse(&output).map_err(|_| texts::bad_answer())?;
            let data = serde_json::to_string(&speakers).map_err(unreadable)?;
            Ok(vec![Request::WriteData(Some(data))])
        }
        (READ, Some(row)) => {
            let mut line = Line::of(&row);
            let read = line.read(&row.text, &output);
            read.ok_or_else(texts::bad_answer)?;
            write(Some(&row), &line)
        }
        _ => Ok(Vec::new()),
    }
}

fn pick(speakers: Option<Vec<Speaker>>) -> Vec<UiNode> {
    let refresh = refresh(speakers.is_some(), "root");
    let voices = voices(&speakers.unwrap_or_default()).into_iter();
    let voices = voices.take(MAX_STYLES).map(|(key, label)| {
        let label = UiKind::Text(Text::Plain(label));
        node(&format!("voice:{key}"), Some("root"), label)
    });
    voices.chain([refresh]).collect()
}

fn set_up(setup: &Setup) -> Vec<UiNode> {
    let dials = DIALS.iter();
    let mut nodes: Vec<_> = dials
        .flat_map(|dial| dial.nodes("root", &[&setup.dials]))
        .collect();
    if !setup.dials.is_empty() {
        nodes.push(button(RESET_DIALS, "root", texts::reset_script()));
    }
    nodes
}

/// The voice of the line, once a speaker is chosen for it.
fn mark(row: &Row, settings: &[Ext]) -> Option<UiNode> {
    let is_heard = row.kind == RowKind::Line && is_spoken(&row.text);
    let voice = Voice::of(row, settings).filter(|_| is_heard)?;
    Some(audio(&voice, "root"))
}

fn audio(voice: &Voice, parent: &str) -> UiNode {
    let audio = UiKind::Audio(Audio {
        label: texts::play(),
        artifact: voice.artifact(),
        action: SYNTHESIZE.into(),
    });
    node("audio", Some(parent), audio)
}

/// How the character speaks this line, which is what changes most while writing.
fn choose_style(row: &Row, settings: &[Ext], speakers: &[Speaker]) -> Option<UiNode> {
    let voice = Voice::of(row, settings).filter(|_| row.kind == RowKind::Line)?;
    let styles = siblings(speakers, &voice.key);
    let options = styles.into_iter().take(MAX_STYLES).map(choice).collect();
    let select = Select {
        slot: STYLE.into(),
        value: Some(voice.key.to_string()),
        options,
    };
    (select.options.len() > 1).then(|| node(STYLE, Some("root"), UiKind::Select(select)))
}

fn choice((key, label): (StyleKey, String)) -> Choice {
    Choice {
        value: key.to_string(),
        label: Text::Plain(label),
    }
}

fn inspect(row: &Row, settings: &[Ext], speakers: Option<Vec<Speaker>>) -> Vec<UiNode> {
    let of_speaker = speaker_voice(row, settings, ID);
    if row.kind == RowKind::Section || of_speaker == SpeakerVoice::Elsewhere {
        return Vec::new();
    }
    let voice = Voice::of(row, settings);
    let mut nodes = vec![node("voice", Some("root"), UiKind::Stack(Direction::Row))];
    let refresh = refresh(speakers.is_some(), "voice");
    if speakers.is_some() || voice.is_some() {
        let select = select(&speakers.unwrap_or_default(), voice.as_ref());
        nodes.push(node(STYLE, Some("voice"), select));
    }
    nodes.push(refresh);
    if let Some(voice) = voice {
        let dials = DIALS.iter();
        nodes.extend(dials.flat_map(|dial| dial.nodes("root", &voice.levels())));
        nodes.push(node(
            "controls",
            Some("root"),
            UiKind::Stack(Direction::Row),
        ));
        if !voice.line.dials.is_empty() {
            nodes.push(button(RESET_DIALS, "controls", texts::follow_script()));
        }
        if is_spoken(&row.text) {
            nodes.push(audio(&voice, "controls"));
            nodes.extend(show_accents(&voice));
        }
    }
    nodes
}

fn show_accents(voice: &Voice) -> Vec<UiNode> {
    let mut nodes = Vec::new();
    let Some((mut labels, mut values, mut fallback)) = voice.accents() else {
        if voice.is_outdated() {
            let note = UiKind::Text(texts::outdated());
            nodes.push(node("outdated", Some("root"), note));
        }
        nodes.push(button(READ, "root", texts::get_reading()));
        return nodes;
    };
    let is_cut = labels.len() > MAX_BARS;
    labels.truncate(MAX_BARS);
    values.truncate(MAX_BARS);
    fallback.truncate(MAX_BARS);
    if !labels.is_empty() {
        let canvas = UiKind::Canvas(Canvas {
            slot: ACCENT.into(),
            values,
            fallback,
            labels,
            min: 0.0,
            max: 1.0,
        });
        nodes.push(node(ACCENT, Some("root"), canvas));
    }
    if is_cut {
        let note = UiKind::Text(texts::cut(MAX_BARS));
        nodes.push(node("cut", Some("root"), note));
    }
    if voice.is_edited() {
        nodes.push(button(RESET_ACCENT, "root", texts::reset_accent()));
    }
    nodes
}

fn select(speakers: &[Speaker], voice: Option<&Voice>) -> UiKind {
    let mut options = Vec::new();
    if voice.is_some_and(|voice| voice.line.own.is_some()) {
        options.push(Choice {
            value: OF_SPEAKER.into(),
            label: of_speaker(),
        });
    }
    let value = voice.map(|voice| voice.key.to_string());
    let styles = styles(speakers).into_iter().take(MAX_STYLES);
    options.extend(styles.map(choice));
    if let Some(value) = &value
        && options.iter().all(|option| option.value != *value)
    {
        options.push(Choice {
            value: value.clone(),
            label: texts::unknown_voice(),
        });
    }
    UiKind::Select(Select {
        slot: STYLE.into(),
        value,
        options,
    })
}

fn refresh(is_known: bool, parent: &str) -> UiNode {
    let label = if is_known {
        texts::refresh_voices()
    } else {
        texts::load_voices()
    };
    button(LIST_SPEAKERS, parent, label)
}

fn list(id: &str, path: &str) -> Request {
    let call = call(route(Method::Get, path), None, None);
    start(id, None, call)
}

fn post(id: &str, row: &Row, path: &str, body: String, save_as: Option<String>) -> Request {
    let call = call(route(Method::Post, path), Some(body), save_as);
    start(id, Some(row.id), call)
}

fn call(route: Route, body: Option<String>, save_as: Option<String>) -> HttpCall {
    HttpCall {
        endpoint: ENGINE.into(),
        route,
        values: Vec::new(),
        query: Vec::new(),
        body,
        wait: None,
        save_as,
    }
}

fn start(id: &str, row: Option<u64>, call: HttpCall) -> Request {
    Request::StartJob(Job {
        id: id.into(),
        row,
        task: Task::SendHttp(call),
    })
}

fn write(row: Option<&Row>, value: &impl Serialize) -> Result<Vec<Request>, Text> {
    let value = serde_json::to_string(value).map_err(unreadable)?;
    Ok(vec![Request::WriteExt(ExtWrite {
        row: row.map(|row| row.id),
        value: Some(value).filter(|value| value != "{}"),
    })])
}

fn route(method: Method, path: &str) -> Route {
    Route {
        method,
        path: path.into(),
    }
}

fn shortcut(name: &str, title: Text, action: &str) -> Shortcut {
    Shortcut {
        name: name.into(),
        title,
        description: None,
        keys: None,
        when: When::Line,
        surface: Surface::Inspector,
        action: action.into(),
    }
}

viiiv_plugin::export!(Coeiroink);

#[cfg(test)]
mod tests;

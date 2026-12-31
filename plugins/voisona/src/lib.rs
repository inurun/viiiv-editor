mod libraries;
mod texts;
mod tsml;
mod voice;

use serde::Serialize;
use serde_json::{Value, json};
use viiiv_plugin::{
    Audio, Canvas, Capability, Choice, Context, Direction, Endpoint, Event, Ext, ExtWrite, Guest,
    HttpCall, Job, JobResult, Manifest, Method, OF_SPEAKER, Pending, Request, Route, Row, RowKind,
    Select, Shortcut, Slider, SlotChange, SlotValue, SpeakerVoice, Subject, Surface, Task, Text,
    Tier, UiKind, UiNode, View, Wait, When, button, is_spoken, node, of_speaker, speaker_voice,
    turn, unknown_action, unknown_input, unreadable, voices_of_cast,
};

use libraries::{Library, Styles};
use voice::{DIALS, ID, Line, MAX_CHARS, NAMESPACE, Setup, Voice, VoiceKey, are_heard, sayable};

const APP: &str = "app";
const DEFAULT_ORIGIN: &str = "http://127.0.0.1:32766";
const VOICES: &str = "/api/talk/v1/voices";
const VOICE: &str = "/api/talk/v1/voices/{voice_name}/{voice_version}";
const ANALYSES: &str = "/api/talk/v1/text-analyses";
const ANALYSIS: &str = "/api/talk/v1/text-analyses/{uuid}";
const SYNTHESES: &str = "/api/talk/v1/speech-syntheses";
const SYNTHESIS: &str = "/api/talk/v1/speech-syntheses/{uuid}";
const WAV: &str = "/api/talk/v1/speech-syntheses/{uuid}/wav";
/// The queue of the app is full.
const CONFLICT: u16 = 409;
const SUCCEEDED: &str = "succeeded";

const LIST_VOICES: &str = "speakers";
/// The start of the job that asks for the styles of a voice, before how many may still follow.
const STYLES: &str = "styles:";
/// Of the 8 jobs that may follow an action, the list is the first.
const STYLES_AFTER_LIST: usize = 7;
const LOAD_STYLES: &str = "load-styles";
const READ: &str = "read";
const ANALYZED: &str = "analyzed";
const SYNTHESIZE: &str = "synthesize";
/// The starts of the jobs of a voice, before the artifact and the voice that were asked for.
const ASKED: &str = "asked:";
const MADE: &str = "made:";
const FETCHED: &str = "fetched:";
const REMOVED: &str = "removed:";
const RESET_ACCENT: &str = "reset-accent";
const RESET_DIALS: &str = "reset-dials";
const SPEAKER: &str = "voice";
const STYLE: &str = "style";
/// The start of the slot of one style, before its number. In the script the voice follows.
const WEIGHT: &str = "style:";
const OF_SCRIPT: &str = "of-script";
const ACCENT: &str = "accent";

/// Together within the limit of a tree.
const MAX_BARS: usize = 1_000;
const MAX_VOICES: usize = 500;
const MAX_STYLES: usize = 50;
const MAX_SETUP_NODES: usize = 800;

struct VoiSona;

impl Guest for VoiSona {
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
                    name: APP.into(),
                    origin: DEFAULT_ORIGIN.into(),
                    routes: vec![
                        route(Method::Get, VOICES),
                        route(Method::Get, VOICE),
                        route(Method::Post, ANALYSES),
                        route(Method::Get, ANALYSIS),
                        route(Method::Post, SYNTHESES),
                        route(Method::Get, SYNTHESIS),
                        route(Method::Get, WAV),
                        route(Method::Delete, SYNTHESIS),
                    ],
                    has_login: true,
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
        let settings = &context.settings;
        let libraries = || Library::parse(context.data.as_deref()?);
        match (view.surface, view.subject) {
            // Asked about every line, so it reads no list of voices.
            (Surface::LineRow, Subject::Row(row)) => nodes.extend(mark(&row, settings)),
            (Surface::LineForm, Subject::Row(row)) => {
                let libraries = libraries().unwrap_or_default();
                nodes.extend(choose_style(&row, settings, &libraries));
            }
            (_, Subject::Row(row)) => nodes.extend(inspect(&row, settings, libraries())),
            (Surface::SettingsPage, _) => {
                nodes.extend(set_up(settings, &libraries().unwrap_or_default()));
            }
            (_, Subject::Script(_)) => nodes.extend(pick(libraries())),
            (_, Subject::None) => {}
        }
        nodes
    }

    fn update(event: Event, context: Context) -> Result<Vec<Request>, Text> {
        let settings = &context.settings;
        let libraries = || context.data.as_deref().and_then(Library::parse);
        match event {
            Event::Action(event) => match (event.action.as_str(), event.view.subject) {
                (LIST_VOICES, _) => Ok(vec![start(LIST_VOICES, None, get(VOICES, &[]))]),
                (RESET_DIALS, Subject::Script(_)) => write(None, &Setup::default()),
                (LOAD_STYLES, Subject::Row(row)) => {
                    let voice = Voice::of(&row, settings).ok_or_else(texts::choose_voice)?;
                    let libraries = libraries().unwrap_or_default();
                    let library = find(&libraries, &voice.key).ok_or_else(texts::unknown_voice)?;
                    Ok(vec![load_styles(library, 0)])
                }
                (action, Subject::Row(row)) => act(action, &row, settings),
                (_, Subject::Script(_) | Subject::None) => Err(texts::select_line()),
            },
            Event::SlotChanged(SlotChange { view, slot, value }) => {
                let libraries = libraries().unwrap_or_default();
                match view.subject {
                    Subject::Row(row) => change(&row, settings, &libraries, &slot, &value),
                    Subject::Script(_) => change_setup(settings, &libraries, &slot, &value),
                    Subject::None => Err(unknown_input(&slot)),
                }
            }
            Event::JobFinished(result) => finish(result, settings, libraries().unwrap_or_default()),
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
        READ | SYNTHESIZE if row.text.chars().count() > MAX_CHARS => {
            Err(texts::too_long(MAX_CHARS))
        }
        READ => {
            let body = json!({
                "language": voice.key.language,
                "text": sayable(&row.text),
                "force_enqueue": true,
            });
            let call = post(ANALYSES, body.to_string());
            Ok(vec![start(READ, Some(row), call)])
        }
        SYNTHESIZE => {
            let id = format!("{ASKED}{}:{}", voice.artifact(), voice.key);
            let call = post(SYNTHESES, voice.body());
            Ok(vec![start(&id, Some(row), call)])
        }
        RESET_ACCENT => {
            voice.reset();
            write(Some(row), &voice.line)
        }
        RESET_DIALS => {
            voice.line.dials.clear();
            voice.set_weights(None);
            write(Some(row), &voice.line)
        }
        action => Err(unknown_action(action)),
    }
}

fn change(
    row: &Row,
    settings: &[Ext],
    libraries: &[Library],
    slot: &str,
    value: &SlotValue,
) -> Result<Vec<Request>, Text> {
    let mut line = Line::of(row);
    if turn(&DIALS, slot, value, &mut line.dials)? {
        return write(Some(row), &line);
    }
    let voice = Voice::of(row, settings);
    if slot == SPEAKER {
        line.own = match value {
            SlotValue::Unset => None,
            SlotValue::Text(voice) if voice == OF_SPEAKER => None,
            SlotValue::Text(chosen) => {
                let of_speaker = voice.and_then(|voice| voice.of_speaker);
                let chosen = VoiceKey::parse(chosen).ok_or_else(texts::bad_voice)?;
                // It follows its speaker again.
                Some(chosen).filter(|chosen| of_speaker.as_ref() != Some(chosen))
            }
            _ => return Err(texts::bad_voice()),
        };
        return write(Some(row), &line);
    }
    let mut voice = voice.ok_or_else(texts::choose_voice)?;
    let styles = || styles_of(libraries, &voice.key).ok_or_else(texts::no_styles);
    match (slot, value) {
        (ACCENT, SlotValue::Unset) => voice.reset(),
        (ACCENT, SlotValue::Numbers(values)) => {
            let (accents, _) = voice.accents().ok_or_else(texts::not_read)?;
            if values.len() != accents.labels.len().min(MAX_BARS) {
                return Err(texts::bad_accent());
            }
            voice.edit(values).ok_or_else(texts::not_read)?;
        }
        (ACCENT, _) => return Err(texts::bad_accent()),
        (STYLE, SlotValue::Unset) => voice.set_weights(None),
        (STYLE, SlotValue::Text(style)) if style == OF_SCRIPT => voice.set_weights(None),
        (STYLE, SlotValue::Text(style)) => {
            let mut weights = vec![0.0; styles()?.names.len()];
            let weight = style.parse().ok().and_then(|at: usize| weights.get_mut(at));
            *weight.ok_or_else(|| unknown_input(slot))? = 1.0;
            voice.set_weights(Some(weights));
        }
        _ => {
            let at = slot.strip_prefix(WEIGHT).and_then(|at| at.parse().ok());
            let at: usize = at.ok_or_else(|| unknown_input(slot))?;
            let inherited = voice.inherited_weights();
            let styles = styles()?;
            let inherited = weights_of(styles, inherited);
            let weights = voice.own_weights().unwrap_or(&inherited);
            let weights = weigh(
                slot,
                weights_of(styles, Some(weights)),
                &inherited,
                at,
                value,
            )?;
            voice.set_weights(Some(weights));
        }
    }
    write(Some(row), &voice.line)
}

fn change_setup(
    settings: &[Ext],
    libraries: &[Library],
    slot: &str,
    value: &SlotValue,
) -> Result<Vec<Request>, Text> {
    let mut setup = Setup::of(settings);
    if !turn(&DIALS, slot, value, &mut setup.dials)? {
        let style = slot.strip_prefix(WEIGHT).and_then(|it| it.split_once(':'));
        let style = style.and_then(|(at, voice)| Some((at.parse().ok()?, VoiceKey::parse(voice)?)));
        let (at, voice): (usize, _) = style.ok_or_else(|| unknown_input(slot))?;
        let styles = styles_of(libraries, &voice).ok_or_else(texts::no_styles)?;
        let weights = weights_of(styles, setup.styles.get(&voice));
        let weights = weigh(slot, weights, &styles.usual, at, value)?;
        setup.styles.insert(voice, weights);
    }
    write(None, &setup)
}

/// The weights after one of them has changed.
fn weigh(
    slot: &str,
    mut weights: Vec<f64>,
    fallback: &[f64],
    at: usize,
    value: &SlotValue,
) -> Result<Vec<f64>, Text> {
    let value = match value {
        SlotValue::Number(value) if value.is_finite() => Some(value.clamp(0.0, 1.0)),
        SlotValue::Unset => fallback.get(at).copied(),
        _ => None,
    };
    let (Some(weight), Some(value)) = (weights.get_mut(at), value) else {
        return Err(unknown_input(slot));
    };
    *weight = value;
    if are_heard(&weights) {
        Ok(weights)
    } else {
        Err(texts::silent_style())
    }
}

/// One for each style, whatever was kept.
fn weights_of(styles: &Styles, kept: Option<&Vec<f64>>) -> Vec<f64> {
    let mut weights = kept.unwrap_or(&styles.usual).clone();
    weights.resize(styles.names.len(), 0.0);
    weights
}

fn finish(
    JobResult { id, row, output }: JobResult,
    settings: &[Ext],
    mut libraries: Vec<Library>,
) -> Result<Vec<Request>, Text> {
    // The voice is here already.
    if id.starts_with(REMOVED) {
        return Ok(Vec::new());
    }
    let output = output.map_err(|reason| texts::failed(&reason))?;
    let unexpected = texts::bad_answer;
    if id == LIST_VOICES {
        let libraries = libraries::list(&output, libraries).ok_or_else(unexpected)?;
        return keep(&libraries, settings, STYLES_AFTER_LIST);
    }
    if let Some(left) = id.strip_prefix(STYLES) {
        libraries::detail(&output, &mut libraries).ok_or_else(unexpected)?;
        return keep(&libraries, settings, left.parse().unwrap_or(0));
    }
    let Some(row) = row else {
        return Ok(Vec::new());
    };
    // The app removes the oldest results if it has too many, which could be those that were not fetched yet.
    if let Some(uuid) = id.strip_prefix(FETCHED) {
        let call = HttpCall {
            route: route(Method::Delete, SYNTHESIS),
            ..get(SYNTHESIS, &[uuid])
        };
        return Ok(vec![start(&format!("{REMOVED}{uuid}"), Some(&row), call)]);
    }
    let answer: Value = serde_json::from_str(&output).map_err(|_| unexpected())?;
    let text = |field: &str| answer[field].as_str().ok_or_else(unexpected);
    if id == READ {
        let call = get(ANALYSIS, &[text("uuid")?]);
        return Ok(vec![start(ANALYZED, Some(&row), until_done(call))]);
    }
    if let Some(asked) = id.strip_prefix(ASKED) {
        let call = get(SYNTHESIS, &[text("uuid")?]);
        let id = format!("{MADE}{asked}");
        return Ok(vec![start(&id, Some(&row), until_done(call))]);
    }
    if text("state")? != SUCCEEDED {
        return Err(texts::not_made());
    }
    if id == ANALYZED {
        let mut voice = Voice::of(&row, settings).ok_or_else(texts::choose_voice)?;
        voice.read(text("analyzed_text")?);
        return write(Some(&row), &voice.line);
    }
    let asked = id.strip_prefix(MADE).and_then(|it| it.split_once(':'));
    let Some((artifact, voice)) = asked else {
        return Ok(Vec::new());
    };
    // It speaks with another voice without a word if it does not have this one.
    let voice = VoiceKey::parse(voice).ok_or_else(unexpected)?;
    if text("voice_name")? != voice.name {
        return Err(texts::other_voice(&voice.name));
    }
    let uuid = text("uuid")?;
    let call = HttpCall {
        save_as: Some(artifact.into()),
        ..get(WAV, &[uuid])
    };
    Ok(vec![start(&format!("{FETCHED}{uuid}"), Some(&row), call)])
}

/// Stores the voices, and asks for the styles of the next one if `left` allows it.
fn keep(libraries: &[Library], settings: &[Ext], left: usize) -> Result<Vec<Request>, Text> {
    let data = serde_json::to_string(libraries).map_err(unreadable)?;
    let mut requests = vec![Request::WriteData(Some(data))];
    let used = voices_of_cast(settings, ID);
    let unknown = libraries.iter().filter(|library| library.styles.is_none());
    let next = unknown.min_by_key(|library| !used.contains(&library.key().to_string()));
    if let (Some(library), Some(left)) = (next, left.checked_sub(1)) {
        requests.push(load_styles(library, left));
    }
    Ok(requests)
}

fn find<'a>(libraries: &'a [Library], key: &VoiceKey) -> Option<&'a Library> {
    libraries.iter().find(|library| library.name == key.name)
}

/// Nothing while they are unknown.
fn styles_of<'a>(libraries: &'a [Library], key: &VoiceKey) -> Option<&'a Styles> {
    find(libraries, key)?.styles.as_ref()
}

fn pick(libraries: Option<Vec<Library>>) -> Vec<UiNode> {
    let refresh = refresh(libraries.is_some(), "root");
    let libraries = libraries.unwrap_or_default().into_iter().take(MAX_VOICES);
    let voices = libraries.map(|library| {
        let id = format!("voice:{}", library.key());
        node(&id, Some("root"), UiKind::Text(library.label))
    });
    voices.chain([refresh]).collect()
}

fn set_up(settings: &[Ext], libraries: &[Library]) -> Vec<UiNode> {
    let setup = Setup::of(settings);
    let dials = DIALS.iter();
    let mut nodes: Vec<_> = dials
        .flat_map(|dial| dial.nodes("root", &[&setup.dials]))
        .collect();
    let voices = voices_of_cast(settings, ID).into_iter();
    for voice in voices.filter_map(|voice| VoiceKey::parse(&voice)) {
        let Some(library) = find(libraries, &voice) else {
            continue;
        };
        let Some(styles) = library.styles.as_ref().filter(|it| it.names.len() > 1) else {
            continue;
        };
        if nodes.len() > MAX_SETUP_NODES {
            break;
        }
        let title = UiKind::Text(texts::styles_of(&library.label));
        nodes.push(node(&format!("styles:{voice}"), Some("root"), title));
        let weights = weights_of(styles, setup.styles.get(&voice));
        let slot = |at| format!("{WEIGHT}{at}:{voice}");
        nodes.extend(weigh_styles(styles, &weights, &styles.usual, slot));
    }
    if !setup.is_empty() {
        nodes.push(button(RESET_DIALS, "root", texts::reset_script()));
    }
    nodes
}

fn weigh_styles(
    styles: &Styles,
    weights: &[f64],
    fallback: &[f64],
    slot: impl Fn(usize) -> String,
) -> Vec<UiNode> {
    let names = styles.names.iter().take(MAX_STYLES).enumerate();
    let nodes = names.flat_map(|(at, name)| {
        let slot = slot(at);
        let value = |weights: &[f64]| weights.get(at).map_or(0.0, |it| it.clamp(0.0, 1.0));
        let row = format!("row:{slot}");
        let label = UiKind::Text(texts::style(name, value(weights)));
        let slider = UiKind::Slider(Slider {
            slot: slot.clone(),
            value: value(weights),
            fallback: value(fallback),
            min: 0.0,
            max: 1.0,
        });
        [
            node(&row, Some("root"), UiKind::Stack(Direction::Row)),
            node(&format!("label:{slot}"), Some(&row), label),
            node(&slot, Some(&row), slider),
        ]
    });
    nodes.collect()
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

/// How the character speaks this line, which is what changes most while writing. A mix is in the Inspector.
fn choose_style(row: &Row, settings: &[Ext], libraries: &[Library]) -> Option<UiNode> {
    let voice = Voice::of(row, settings).filter(|_| row.kind == RowKind::Line)?;
    let styles = styles_of(libraries, &voice.key).filter(|styles| styles.names.len() > 1)?;
    let names = styles.names.iter().take(MAX_STYLES).enumerate();
    let of_script = Choice {
        value: OF_SCRIPT.into(),
        label: texts::style_of_script(),
    };
    let choice = |(at, name): (usize, &String)| Choice {
        value: at.to_string(),
        label: Text::plain(name),
    };
    let value = match voice.own_weights() {
        None => Some(OF_SCRIPT.into()),
        Some(weights) => {
            let mut used = weights
                .iter()
                .enumerate()
                .filter(|(_, weight)| **weight > 0.0);
            match (used.next(), used.next()) {
                (Some((at, _)), None) if at < styles.names.len().min(MAX_STYLES) => {
                    Some(at.to_string())
                }
                _ => None,
            }
        }
    };
    let select = UiKind::Select(Select {
        slot: STYLE.into(),
        value,
        options: [of_script].into_iter().chain(names.map(choice)).collect(),
    });
    Some(node(STYLE, Some("root"), select))
}

fn inspect(row: &Row, settings: &[Ext], libraries: Option<Vec<Library>>) -> Vec<UiNode> {
    let of_speaker = speaker_voice(row, settings, ID);
    if row.kind == RowKind::Section || of_speaker == SpeakerVoice::Elsewhere {
        return Vec::new();
    }
    let voice = Voice::of(row, settings);
    let mut nodes = vec![node(
        "voice-row",
        Some("root"),
        UiKind::Stack(Direction::Row),
    )];
    let refresh = refresh(libraries.is_some(), "voice-row");
    let is_known = libraries.is_some();
    let libraries = libraries.unwrap_or_default();
    if is_known || voice.is_some() {
        let select = select(&libraries, voice.as_ref());
        nodes.push(node(SPEAKER, Some("voice-row"), select));
    }
    nodes.push(refresh);
    let Some(voice) = voice else {
        return nodes;
    };
    match find(&libraries, &voice.key).map(|library| &library.styles) {
        Some(Some(styles)) if styles.names.len() > 1 => {
            let inherited = weights_of(styles, voice.inherited_weights());
            let weights = weights_of(styles, voice.own_weights().or(Some(&inherited)));
            let slot = |at| format!("{WEIGHT}{at}");
            nodes.extend(weigh_styles(styles, &weights, &inherited, slot));
        }
        Some(None) => nodes.push(button(LOAD_STYLES, "voice-row", texts::load_styles())),
        _ => {}
    }
    let dials = DIALS.iter();
    nodes.extend(dials.flat_map(|dial| dial.nodes("root", &voice.levels())));
    nodes.push(node(
        "controls",
        Some("root"),
        UiKind::Stack(Direction::Row),
    ));
    if !voice.line.dials.is_empty() || voice.own_weights().is_some() {
        nodes.push(button(RESET_DIALS, "controls", texts::follow_script()));
    }
    if is_spoken(&row.text) {
        nodes.push(audio(&voice, "controls"));
        nodes.extend(show_accents(&voice));
    }
    nodes
}

fn show_accents(voice: &Voice) -> Vec<UiNode> {
    let note = |id: &str, text| node(id, Some("root"), UiKind::Text(text));
    if !voice.has_reading() {
        let read = button(READ, "root", texts::get_reading());
        let outdated = voice.is_outdated();
        let outdated = outdated.then(|| note("outdated", texts::outdated()));
        return outdated.into_iter().chain([read]).collect();
    }
    let accents = voice.accents().filter(|(it, _)| !it.labels.is_empty());
    let Some((accents, original)) = accents else {
        return vec![note("no-accents", texts::no_accents())];
    };
    let values = |highs: &[bool]| {
        let highs = highs.iter().take(MAX_BARS);
        highs.map(|high| f64::from(u8::from(*high))).collect()
    };
    let mut labels = accents.labels;
    let is_cut = labels.len() > MAX_BARS;
    labels.truncate(MAX_BARS);
    let canvas = UiKind::Canvas(Canvas {
        slot: ACCENT.into(),
        values: values(&accents.highs),
        fallback: values(&original),
        labels,
        min: 0.0,
        max: 1.0,
    });
    let mut nodes = vec![node(ACCENT, Some("root"), canvas)];
    if is_cut {
        nodes.push(note("cut", texts::cut(MAX_BARS)));
    }
    if voice.is_edited() {
        nodes.push(button(RESET_ACCENT, "root", texts::reset_accent()));
    }
    nodes
}

fn select(libraries: &[Library], voice: Option<&Voice>) -> UiKind {
    let mut options = Vec::new();
    if voice.is_some_and(|voice| voice.line.own.is_some()) {
        options.push(Choice {
            value: OF_SPEAKER.into(),
            label: of_speaker(),
        });
    }
    options.extend(libraries.iter().take(MAX_VOICES).map(|library| Choice {
        value: library.key().to_string(),
        label: library.label.clone(),
    }));
    let value = voice.map(|voice| voice.key.to_string());
    if let Some(value) = &value
        && options.iter().all(|option| option.value != *value)
    {
        options.push(Choice {
            value: value.clone(),
            label: texts::unknown_voice(),
        });
    }
    UiKind::Select(Select {
        slot: SPEAKER.into(),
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
    button(LIST_VOICES, parent, label)
}

fn load_styles(library: &Library, left: usize) -> Request {
    let call = get(VOICE, &[&library.name, &library.version]);
    start(&format!("{STYLES}{left}"), None, call)
}

fn get(path: &str, values: &[&str]) -> HttpCall {
    HttpCall {
        endpoint: APP.into(),
        route: route(Method::Get, path),
        values: values.iter().map(|&value| value.into()).collect(),
        query: Vec::new(),
        body: None,
        wait: None,
        save_as: None,
    }
}

fn post(path: &str, body: String) -> HttpCall {
    HttpCall {
        route: route(Method::Post, path),
        body: Some(body),
        wait: Some(Wait::Status(CONFLICT)),
        ..get(path, &[])
    }
}

fn until_done(call: HttpCall) -> HttpCall {
    let pending = Pending {
        field: "state".into(),
        values: vec!["queued".into(), "running".into()],
    };
    HttpCall {
        wait: Some(Wait::State(pending)),
        ..call
    }
}

fn start(id: &str, row: Option<&Row>, call: HttpCall) -> Request {
    Request::StartJob(Job {
        id: id.into(),
        row: row.map(|row| row.id),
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

viiiv_plugin::export!(VoiSona);

#[cfg(test)]
mod tests;

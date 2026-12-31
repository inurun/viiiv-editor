mod narrators;
mod texts;
mod voice;

use std::collections::VecDeque;

use serde::Serialize;
use viiiv_plugin::{
    Argument, Audio, Capability, Choice, Command, CommandCall, Context, DialValues, Direction,
    Event, Ext, ExtWrite, Folder, Guest, Job, JobResult, Manifest, OF_SPEAKER, Request, Row,
    RowKind, Select, Shortcut, Slider, SlotChange, SlotValue, SpeakerVoice, Subject, Surface, Task,
    Text, Tier, Turns, UiKind, UiNode, View, When, button, is_spoken, node, of_speaker,
    speaker_voice, turn, unknown_action, unknown_input, unreadable, voices_of_cast,
};

use narrators::{Narrator, queue};
use voice::{DIALS, ID, Line, MAX_CHARS, MAX_EMOTION, NAMESPACE, Setup, Voice, fit};

const PROGRAM: &str = "voicepeak";
const PLACES: [&str; 2] = [
    "/Applications/voicepeak.app/Contents/MacOS/voicepeak",
    r"C:\Program Files\VOICEPEAK\voicepeak.exe",
];
/// The app refuses to run twice at once and crashes if it is started again too soon.
/// Now and then its event loop goes on after the file is made, and it never exits.
/// The longest text takes it a few seconds.
const TURNS: Turns = Turns {
    pause_ms: 1_000,
    limit_ms: 20_000,
    idle_ms: 2_000,
    attempts: 3,
};

const LIST_NARRATORS: &str = "speakers";
/// Also the start of its job, before the narrators that are asked for one after the other.
const LIST_EMOTIONS: &str = "emotions";
/// Of the 8 jobs that may follow an action, the list is the first.
const EMOTIONS_AFTER_LIST: usize = 7;
const SYNTHESIZE: &str = "synthesize";
const RESET: &str = "reset";
const NARRATOR: &str = "voice";
const EMOTION: &str = "emotion";
const OF_SCRIPT: &str = "of-script";
const NEUTRAL: &str = "neutral";

/// Together within the limit of a tree.
const MAX_NARRATORS: usize = 500;
const MAX_EMOTIONS: usize = 50;
const MAX_SETUP_NODES: usize = 800;

struct Voicepeak;

impl Guest for Voicepeak {
    fn describe() -> Manifest {
        let text = |start: &str| Argument::Text(start.into());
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
                command(
                    LIST_NARRATORS,
                    vec![Argument::Literal("--list-narrator".into())],
                ),
                command(LIST_EMOTIONS, vec![text("--list-emotion=")]),
                command(
                    SYNTHESIZE,
                    vec![
                        text("--say="),
                        text("--narrator="),
                        text("--emotion="),
                        text("--speed="),
                        text("--pitch="),
                        Argument::Literal("--out".into()),
                        Argument::Output,
                    ],
                ),
            ],
            shortcuts: vec![Shortcut {
                name: "make-voice".into(),
                title: texts::make_voice(),
                description: None,
                keys: None,
                when: When::Line,
                surface: Surface::Inspector,
                action: SYNTHESIZE.into(),
            }],
        }
    }

    fn render(view: View, context: Context) -> Vec<UiNode> {
        let mut nodes = vec![node("root", None, UiKind::Stack(Direction::Column))];
        let settings = &context.settings;
        let narrators = || Narrator::parse(context.data.as_deref()?);
        match (view.surface, view.subject) {
            // Asked about every line, so it reads no list of voices.
            (Surface::LineRow, Subject::Row(row)) => nodes.extend(mark(&row, settings)),
            (Surface::LineForm, Subject::Row(row)) => {
                let narrators = narrators().unwrap_or_default();
                nodes.extend(choose_emotion(&row, settings, &narrators));
            }
            (_, Subject::Row(row)) => nodes.extend(inspect(&row, settings, narrators())),
            (Surface::SettingsPage, _) => {
                nodes.extend(set_up(settings, &narrators().unwrap_or_default()));
            }
            (_, Subject::Script(_)) => nodes.extend(pick(narrators())),
            (_, Subject::None) => {}
        }
        nodes
    }

    fn update(event: Event, context: Context) -> Result<Vec<Request>, Text> {
        let settings = &context.settings;
        let narrators = context.data.as_deref().and_then(Narrator::parse);
        match event {
            Event::Action(event) => match (event.action.as_str(), event.view.subject) {
                (LIST_NARRATORS, _) => Ok(vec![start(
                    LIST_NARRATORS,
                    LIST_NARRATORS,
                    None,
                    Vec::new(),
                )]),
                (RESET, Subject::Script(_)) => write(None, &Setup::default()),
                (action, Subject::Row(row)) => act(action, &row, settings, narrators),
                (_, Subject::Script(_) | Subject::None) => Err(texts::select_line()),
            },
            Event::SlotChanged(SlotChange { view, slot, value }) => {
                let narrators = narrators.unwrap_or_default();
                let value = whole(value);
                match view.subject {
                    Subject::Row(row) => change(&row, settings, &narrators, &slot, &value),
                    Subject::Script(_) => change_setup(settings, &narrators, &slot, &value),
                    Subject::None => Err(unknown_input(&slot)),
                }
            }
            Event::JobFinished(result) => finish(result, settings, narrators.unwrap_or_default()),
            Event::Rows(_) | Event::Export(_) | Event::Check(_) | Event::Checked(_) => {
                Ok(Vec::new())
            }
        }
    }
}

/// The app takes no fractions.
fn whole(value: SlotValue) -> SlotValue {
    match value {
        SlotValue::Number(value) => SlotValue::Number(value.round()),
        other => other,
    }
}

fn act(
    action: &str,
    row: &Row,
    settings: &[Ext],
    narrators: Option<Vec<Narrator>>,
) -> Result<Vec<Request>, Text> {
    let mut voice = Voice::of(row, settings).ok_or_else(texts::choose_voice)?;
    match action {
        SYNTHESIZE => {
            if !is_spoken(&row.text) {
                return Err(texts::write_text());
            }
            if voice.is_too_long() {
                return Err(texts::too_long(MAX_CHARS));
            }
            check(&voice, &narrators.ok_or_else(texts::voices_first)?)?;
            let values = voice.values().into_iter().chain([voice.artifact()]);
            let values = values.collect();
            Ok(vec![start(SYNTHESIZE, SYNTHESIZE, Some(row), values)])
        }
        LIST_EMOTIONS => Ok(ask_emotions([voice.narrator].into()).into_iter().collect()),
        RESET => {
            voice.line.dials.clear();
            voice.set_emotions(DialValues::new());
            write(Some(row), &voice.line)
        }
        action => Err(unknown_action(action)),
    }
}

/// The app crashes without a reason if it does not have one of them.
fn check(voice: &Voice, narrators: &[Narrator]) -> Result<(), Text> {
    let name = &voice.narrator;
    let narrator = find(narrators, name).ok_or_else(|| texts::no_narrator(name))?;
    let used = voice.emotions();
    if used.is_empty() {
        return Ok(());
    }
    let known = narrator.emotions.as_ref();
    let known = known.ok_or_else(|| texts::emotions_first(name))?;
    let mut used = used.keys();
    match used.find(|used| known.iter().all(|it| it != *used)) {
        Some(unknown) => Err(texts::no_such_emotion(name, unknown)),
        None => Ok(()),
    }
}

fn change(
    row: &Row,
    settings: &[Ext],
    narrators: &[Narrator],
    slot: &str,
    value: &SlotValue,
) -> Result<Vec<Request>, Text> {
    let mut line = Line::of(row);
    if turn(&DIALS, slot, value, &mut line.dials)? {
        return write(Some(row), &line);
    }
    let voice = Voice::of(row, settings);
    if slot == NARRATOR {
        line.own = match value {
            SlotValue::Unset => None,
            SlotValue::Text(voice) if voice == OF_SPEAKER => None,
            SlotValue::Text(chosen) if find(narrators, chosen).is_some() => {
                let of_speaker = voice.and_then(|voice| voice.of_speaker);
                // It follows its speaker again.
                Some(chosen.clone()).filter(|chosen| of_speaker.as_ref() != Some(chosen))
            }
            _ => return Err(texts::bad_voice()),
        };
        return write(Some(row), &line);
    }
    let mut voice = voice.ok_or_else(texts::choose_voice)?;
    let emotions = emotions_of(narrators, &voice.narrator)
        .ok_or_else(|| texts::emotions_first(&voice.narrator))?;
    let levels = if slot == EMOTION {
        choose(emotions, slot, value)?
    } else {
        let mut levels = voice.own_emotions().cloned().unwrap_or_default();
        let mut names = emotions.iter();
        let name = names.find(|name| slot_of(name) == slot);
        set_level(&mut levels, name, slot, value)?;
        levels
    };
    voice.set_emotions(levels);
    write(Some(row), &voice.line)
}

/// One emotion alone, none, or what the script says.
fn choose(emotions: &[String], slot: &str, value: &SlotValue) -> Result<DialValues, Text> {
    let chosen = match value {
        SlotValue::Unset => return Ok(DialValues::new()),
        SlotValue::Text(chosen) if chosen == OF_SCRIPT => return Ok(DialValues::new()),
        SlotValue::Text(chosen) => chosen,
        _ => return Err(unknown_input(slot)),
    };
    if chosen != NEUTRAL && emotions.iter().all(|name| slot_of(name) != *chosen) {
        return Err(unknown_input(slot));
    }
    let level = |name: &String| {
        if slot_of(name) == *chosen {
            MAX_EMOTION
        } else {
            0.0
        }
    };
    let levels = emotions.iter().map(|name| (name.clone(), level(name)));
    Ok(levels.collect())
}

fn change_setup(
    settings: &[Ext],
    narrators: &[Narrator],
    slot: &str,
    value: &SlotValue,
) -> Result<Vec<Request>, Text> {
    let mut setup = Setup::of(settings);
    if !turn(&DIALS, slot, value, &mut setup.dials)? {
        let found = narrators.iter().find_map(|narrator| {
            let mut names = narrator.emotions.iter().flatten();
            let name = names.find(|name| slot_in_script(name, &narrator.name) == slot)?;
            Some((&narrator.name, name))
        });
        let (narrator, name) = found.ok_or_else(|| unknown_input(slot))?;
        let levels = setup.emotions.entry(narrator.clone()).or_default();
        set_level(levels, Some(name), slot, value)?;
        setup.emotions.retain(|_, levels| !levels.is_empty());
    }
    write(None, &setup)
}

fn set_level(
    levels: &mut DialValues,
    name: Option<&String>,
    slot: &str,
    value: &SlotValue,
) -> Result<(), Text> {
    let name = name.ok_or_else(|| unknown_input(slot))?;
    match value {
        SlotValue::Unset => levels.remove(name),
        SlotValue::Number(value) => levels.insert(name.clone(), fit(*value)),
        _ => return Err(unknown_input(slot)),
    };
    Ok(())
}

fn slot_of(emotion: &str) -> String {
    format!("{EMOTION}:{emotion}")
}

fn slot_in_script(emotion: &str, narrator: &str) -> String {
    format!("{EMOTION}:{emotion}:{narrator}")
}

fn finish(
    JobResult { id, output, .. }: JobResult,
    settings: &[Ext],
    mut narrators: Vec<Narrator>,
) -> Result<Vec<Request>, Text> {
    let printed = output.map_err(|reason| texts::failed(&reason))?;
    let left = if id == LIST_NARRATORS {
        narrators = narrators::list(&printed, narrators);
        if narrators.is_empty() {
            return Err(texts::no_narrators());
        }
        queue(
            &narrators,
            &voices_of_cast(settings, ID),
            EMOTIONS_AFTER_LIST,
        )
    } else if let Some(asked) = id.strip_prefix(LIST_EMOTIONS) {
        let mut asked: VecDeque<_> = asked.lines().skip(1).map(str::to_owned).collect();
        if let Some(name) = asked.pop_front() {
            narrators::detail(&printed, &name, &mut narrators);
        }
        asked
    } else {
        return Ok(Vec::new());
    };
    let data = serde_json::to_string(&narrators).map_err(unreadable)?;
    let stored = Request::WriteData(Some(data));
    Ok([stored].into_iter().chain(ask_emotions(left)).collect())
}

/// Asks for those of the first, and then for the others. Jobs at the same time would overwrite what the others have stored.
fn ask_emotions(narrators: VecDeque<String>) -> Option<Request> {
    let first = narrators.front()?.clone();
    let names = narrators.into_iter().map(|name| format!("\n{name}"));
    let id = [LIST_EMOTIONS.to_owned()].into_iter().chain(names);
    let id: String = id.collect();
    Some(start(&id, LIST_EMOTIONS, None, vec![first]))
}

fn find<'a>(narrators: &'a [Narrator], name: &str) -> Option<&'a Narrator> {
    narrators.iter().find(|narrator| narrator.name == name)
}

/// Nothing while they are unknown.
fn emotions_of<'a>(narrators: &'a [Narrator], name: &str) -> Option<&'a Vec<String>> {
    find(narrators, name)?.emotions.as_ref()
}

fn pick(narrators: Option<Vec<Narrator>>) -> Vec<UiNode> {
    let refresh = refresh(narrators.is_some(), "root");
    let narrators = narrators.unwrap_or_default().into_iter();
    let voices = narrators.take(MAX_NARRATORS).map(|Narrator { name, .. }| {
        let id = format!("voice:{name}");
        node(&id, Some("root"), UiKind::Text(Text::Plain(name)))
    });
    voices.chain([refresh]).collect()
}

fn set_up(settings: &[Ext], narrators: &[Narrator]) -> Vec<UiNode> {
    let setup = Setup::of(settings);
    let dials = DIALS.iter();
    let mut nodes: Vec<_> = dials
        .flat_map(|dial| dial.nodes("root", &[&setup.dials]))
        .collect();
    for narrator in voices_of_cast(settings, ID) {
        let emotions = emotions_of(narrators, &narrator).filter(|it| !it.is_empty());
        let Some(emotions) = emotions else {
            continue;
        };
        if nodes.len() > MAX_SETUP_NODES {
            break;
        }
        let title = UiKind::Text(texts::emotions_of(&narrator));
        nodes.push(node(&format!("emotions:{narrator}"), Some("root"), title));
        nodes.extend(emotions.iter().take(MAX_EMOTIONS).flat_map(|name| {
            let level = setup.emotion(&narrator, name);
            show_level(name, slot_in_script(name, &narrator), level, 0.0)
        }));
    }
    if !setup.is_empty() {
        nodes.push(button(RESET, "root", texts::reset_script()));
    }
    nodes
}

fn show_level(name: &str, slot: String, value: f64, fallback: f64) -> [UiNode; 3] {
    let row = format!("row:{slot}");
    let label = UiKind::Text(texts::emotion_level(name, value));
    let slider = UiKind::Slider(Slider {
        slot: slot.clone(),
        value,
        fallback,
        min: 0.0,
        max: MAX_EMOTION,
    });
    [
        node(&row, Some("root"), UiKind::Stack(Direction::Row)),
        node(&format!("label:{slot}"), Some(&row), label),
        node(&slot, Some(&row), slider),
    ]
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

/// How the narrator feels in this line, which is what changes most while writing. A mix is in the Inspector.
fn choose_emotion(row: &Row, settings: &[Ext], narrators: &[Narrator]) -> Option<UiNode> {
    let voice = Voice::of(row, settings).filter(|_| row.kind == RowKind::Line)?;
    let emotions = emotions_of(narrators, &voice.narrator).filter(|it| !it.is_empty())?;
    let choice = |value: String, label| Choice { value, label };
    let names = emotions.iter().take(MAX_EMOTIONS);
    let options = [
        choice(OF_SCRIPT.into(), texts::emotion_of_script()),
        choice(NEUTRAL.into(), texts::no_emotion()),
    ];
    let options = options
        .into_iter()
        .chain(names.map(|name| choice(slot_of(name), texts::emotion(name))));
    let options: Vec<_> = options.collect();
    let heard = voice.emotions();
    let mut heard = heard.keys();
    let value = match (voice.own_emotions(), heard.next(), heard.next()) {
        (None, ..) => Some(OF_SCRIPT.to_owned()),
        (Some(_), None, _) => Some(NEUTRAL.to_owned()),
        (Some(_), Some(only), None) => Some(slot_of(only)),
        _ => None,
    };
    let select = UiKind::Select(Select {
        slot: EMOTION.into(),
        value: value.filter(|value| options.iter().any(|it| it.value == *value)),
        options,
    });
    Some(node(EMOTION, Some("root"), select))
}

fn inspect(row: &Row, settings: &[Ext], narrators: Option<Vec<Narrator>>) -> Vec<UiNode> {
    let of_speaker = speaker_voice(row, settings, ID);
    if row.kind == RowKind::Section || of_speaker == SpeakerVoice::Elsewhere {
        return Vec::new();
    }
    let stack = |id| node(id, Some("root"), UiKind::Stack(Direction::Row));
    let voice = Voice::of(row, settings);
    let mut nodes = vec![stack("voice-row")];
    let is_known = narrators.is_some();
    let narrators = narrators.unwrap_or_default();
    if is_known || voice.is_some() {
        let select = select(&narrators, voice.as_ref());
        nodes.push(node(NARRATOR, Some("voice-row"), select));
    }
    nodes.push(refresh(is_known, "voice-row"));
    let Some(voice) = voice else {
        return nodes;
    };
    match find(&narrators, &voice.narrator).map(|narrator| &narrator.emotions) {
        Some(Some(emotions)) => {
            nodes.extend(emotions.iter().take(MAX_EMOTIONS).flat_map(|name| {
                let fallback = voice.inherited_emotion(name);
                show_level(name, slot_of(name), voice.emotion(name), fallback)
            }));
        }
        Some(None) => nodes.push(button(LIST_EMOTIONS, "voice-row", texts::load_emotions())),
        None => {}
    }
    let dials = DIALS.iter();
    nodes.extend(dials.flat_map(|dial| dial.nodes("root", &voice.levels())));
    nodes.push(stack("controls"));
    if !voice.line.dials.is_empty() || voice.own_emotions().is_some() {
        nodes.push(button(RESET, "controls", texts::follow_script()));
    }
    if is_spoken(&row.text) {
        nodes.push(audio(&voice, "controls"));
        if voice.is_too_long() {
            let note = UiKind::Text(texts::too_long(MAX_CHARS));
            nodes.push(node("too-long", Some("root"), note));
        }
    }
    nodes
}

fn select(narrators: &[Narrator], voice: Option<&Voice>) -> UiKind {
    let mut options = Vec::new();
    if voice.is_some_and(|voice| voice.line.own.is_some()) {
        options.push(Choice {
            value: OF_SPEAKER.into(),
            label: of_speaker(),
        });
    }
    let names = narrators.iter().take(MAX_NARRATORS).map(|it| &it.name);
    options.extend(names.map(|name| Choice {
        value: name.clone(),
        label: Text::plain(name),
    }));
    let value = voice.map(|voice| voice.narrator.clone());
    if let Some(value) = &value
        && options.iter().all(|option| option.value != *value)
    {
        options.push(Choice {
            value: value.clone(),
            label: texts::unknown_voice(),
        });
    }
    UiKind::Select(Select {
        slot: NARRATOR.into(),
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
    button(LIST_NARRATORS, parent, label)
}

fn command(name: &str, args: Vec<Argument>) -> Capability {
    Capability::RunCommand(Command {
        name: name.into(),
        program: PROGRAM.into(),
        places: PLACES.map(Into::into).into(),
        args,
        folder: Folder::Artifacts,
        turns: Some(TURNS),
    })
}

fn start(id: &str, command: &str, row: Option<&Row>, values: Vec<String>) -> Request {
    Request::StartJob(Job {
        id: id.into(),
        row: row.map(|row| row.id),
        task: Task::RunCommand(CommandCall {
            command: command.into(),
            values,
        }),
    })
}

fn write(row: Option<&Row>, value: &impl Serialize) -> Result<Vec<Request>, Text> {
    let value = serde_json::to_string(value).map_err(unreadable)?;
    Ok(vec![Request::WriteExt(ExtWrite {
        row: row.map(|row| row.id),
        value: Some(value).filter(|value| value != "{}"),
    })])
}

viiiv_plugin::export!(Voicepeak);

#[cfg(test)]
mod tests;

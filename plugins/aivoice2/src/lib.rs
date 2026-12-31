mod texts;
mod voice;

use serde::Serialize;
use viiiv_aivoice2::{Character, Failure};
use viiiv_plugin::{
    Argument, Audio, Capability, Choice, Command, CommandCall, Context, DialValues, Direction,
    Event, Ext, ExtWrite, Folder, Guest, Job, JobResult, Manifest, OF_SPEAKER, Request, Row,
    RowKind, Select, Shortcut, Slider, SlotChange, SlotValue, SpeakerVoice, Subject, Surface, Task,
    Text, Tier, Turns, UiKind, UiNode, View, When, button, is_spoken, node, of_speaker,
    speaker_voice, turn, unknown_action, unknown_input, unreadable, voices_of_cast,
};

use voice::{DIALS, ID, Line, MAX_CHARS, MAX_STYLE, NAMESPACE, Setup, Voice, fit, round};

/// The helper that comes with viiiv. It operates the app, which has no commands of its own.
const PROGRAM: &str = "viiiv-aivoice2";
const PLACES: [&str; 1] = ["/Applications/viiiv.app/Contents/MacOS/viiiv-aivoice2"];
/// There is only one window to operate. The helper gives up by itself within 2 minutes and then tidies up.
/// It makes its file at the very end.
const TURNS: Turns = Turns {
    pause_ms: 500,
    limit_ms: 140_000,
    idle_ms: 5_000,
    attempts: 1,
};

const LIST: &str = "speakers";
const SYNTHESIZE: &str = "synthesize";
const RESET: &str = "reset";
const CHARACTER: &str = "voice";
const STYLE: &str = "style";
const OF_SCRIPT: &str = "of-script";
const NEUTRAL: &str = "neutral";

/// Together within the limit of a tree.
const MAX_STYLES: usize = 50;
const MAX_SETUP_NODES: usize = 800;

struct Aivoice2;

impl Guest for Aivoice2 {
    fn describe() -> Manifest {
        let literal = |text: &str| Argument::Literal(text.into());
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
                command(LIST, vec![literal("list")]),
                command(
                    SYNTHESIZE,
                    vec![
                        literal("speak"),
                        text("--text="),
                        text("--character="),
                        text("--volume="),
                        text("--speed="),
                        text("--pitch="),
                        text("--range="),
                        text("--styles="),
                        text("--position="),
                        literal("--out"),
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
        let characters = || parse(context.data.as_deref()?);
        match (view.surface, view.subject) {
            // Asked about every line, so it reads no list of voices.
            (Surface::LineRow, Subject::Row(row)) => nodes.extend(mark(&row, settings)),
            (Surface::LineForm, Subject::Row(row)) => {
                let characters = characters().unwrap_or_default();
                nodes.extend(choose_style(&row, settings, &characters));
            }
            (_, Subject::Row(row)) => nodes.extend(inspect(&row, settings, characters())),
            (Surface::SettingsPage, _) => {
                nodes.extend(set_up(settings, &characters().unwrap_or_default()));
            }
            (_, Subject::Script(_)) => nodes.extend(pick(characters())),
            (_, Subject::None) => {}
        }
        nodes
    }

    fn update(event: Event, context: Context) -> Result<Vec<Request>, Text> {
        let settings = &context.settings;
        let characters = context.data.as_deref().and_then(parse);
        match event {
            Event::Action(event) => match (event.action.as_str(), event.view.subject) {
                (LIST, _) => Ok(vec![start(LIST, None, Vec::new())]),
                (RESET, Subject::Script(_)) => write(None, &Setup::default()),
                (action, Subject::Row(row)) => act(action, &row, settings, characters),
                (_, Subject::Script(_) | Subject::None) => Err(texts::select_line()),
            },
            Event::SlotChanged(SlotChange { view, slot, value }) => {
                let characters = characters.unwrap_or_default();
                let value = rounded(value);
                match view.subject {
                    Subject::Row(row) => change(&row, settings, &characters, &slot, &value),
                    Subject::Script(_) => change_setup(settings, &characters, &slot, &value),
                    Subject::None => Err(unknown_input(&slot)),
                }
            }
            Event::JobFinished(result) => finish(result),
            Event::Rows(_) | Event::Export(_) | Event::Check(_) | Event::Checked(_) => {
                Ok(Vec::new())
            }
        }
    }
}

fn rounded(value: SlotValue) -> SlotValue {
    match value {
        SlotValue::Number(value) => SlotValue::Number(round(value)),
        other => other,
    }
}

fn act(
    action: &str,
    row: &Row,
    settings: &[Ext],
    characters: Option<Vec<Character>>,
) -> Result<Vec<Request>, Text> {
    let mut voice = Voice::of(row, settings).ok_or_else(texts::choose_character)?;
    match action {
        SYNTHESIZE => {
            if !is_spoken(&row.text) {
                return Err(texts::write_text());
            }
            if voice.is_too_long() {
                return Err(texts::too_long(MAX_CHARS));
            }
            let position = check(&voice, &characters.ok_or_else(texts::characters_first)?)?;
            let values = voice.values().into_iter();
            let values = values.chain([position.to_string(), voice.artifact()]);
            Ok(vec![start(SYNTHESIZE, Some(row), values.collect())])
        }
        RESET => {
            voice.line.dials.clear();
            voice.set_styles(DialValues::new());
            write(Some(row), &voice.line)
        }
        action => Err(unknown_action(action)),
    }
}

/// Finds what is missing without the app. Returns where the helper looks for the character first.
fn check(voice: &Voice, characters: &[Character]) -> Result<usize, Text> {
    let name = &voice.character;
    let index = characters.iter().position(|it| it.name == *name);
    let index = index.ok_or_else(|| texts::no_character(name))?;
    let known = &characters[index].styles;
    let used = voice.styles();
    let mut used = used.keys();
    match used.find(|used| known.iter().all(|it| it != *used)) {
        Some(unknown) => Err(texts::no_such_style(name, unknown)),
        None => Ok(index + 1),
    }
}

fn change(
    row: &Row,
    settings: &[Ext],
    characters: &[Character],
    slot: &str,
    value: &SlotValue,
) -> Result<Vec<Request>, Text> {
    let mut line = Line::of(row);
    if turn(&DIALS, slot, value, &mut line.dials)? {
        return write(Some(row), &line);
    }
    let voice = Voice::of(row, settings);
    if slot == CHARACTER {
        line.own = match value {
            SlotValue::Unset => None,
            SlotValue::Text(voice) if voice == OF_SPEAKER => None,
            SlotValue::Text(chosen) if find(characters, chosen).is_some() => {
                let of_speaker = voice.and_then(|voice| voice.of_speaker);
                // It follows its speaker again.
                Some(chosen.clone()).filter(|chosen| of_speaker.as_ref() != Some(chosen))
            }
            _ => return Err(texts::bad_character()),
        };
        return write(Some(row), &line);
    }
    let mut voice = voice.ok_or_else(texts::choose_character)?;
    let styles = styles_of(characters, &voice.character).ok_or_else(texts::characters_first)?;
    let levels = if slot == STYLE {
        choose(styles, slot, value)?
    } else {
        let mut levels = voice.own_styles().cloned().unwrap_or_default();
        let mut names = styles.iter();
        let name = names.find(|name| slot_of(name) == slot);
        set_level(&mut levels, name, slot, value)?;
        levels
    };
    voice.set_styles(levels);
    write(Some(row), &voice.line)
}

/// One style alone, none, or what the script says.
fn choose(styles: &[String], slot: &str, value: &SlotValue) -> Result<DialValues, Text> {
    let chosen = match value {
        SlotValue::Unset => return Ok(DialValues::new()),
        SlotValue::Text(chosen) if chosen == OF_SCRIPT => return Ok(DialValues::new()),
        SlotValue::Text(chosen) => chosen,
        _ => return Err(unknown_input(slot)),
    };
    if chosen != NEUTRAL && styles.iter().all(|name| slot_of(name) != *chosen) {
        return Err(unknown_input(slot));
    }
    let level = |name: &String| {
        if slot_of(name) == *chosen {
            MAX_STYLE
        } else {
            0.0
        }
    };
    let levels = styles.iter().map(|name| (name.clone(), level(name)));
    Ok(levels.collect())
}

fn change_setup(
    settings: &[Ext],
    characters: &[Character],
    slot: &str,
    value: &SlotValue,
) -> Result<Vec<Request>, Text> {
    let mut setup = Setup::of(settings);
    if !turn(&DIALS, slot, value, &mut setup.dials)? {
        let found = characters.iter().find_map(|character| {
            let mut names = character.styles.iter();
            let name = names.find(|name| slot_in_script(name, &character.name) == slot)?;
            Some((&character.name, name))
        });
        let (character, name) = found.ok_or_else(|| unknown_input(slot))?;
        let levels = setup.styles.entry(character.clone()).or_default();
        set_level(levels, Some(name), slot, value)?;
        setup.styles.retain(|_, levels| !levels.is_empty());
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

fn slot_of(style: &str) -> String {
    format!("{STYLE}:{style}")
}

fn slot_in_script(style: &str, character: &str) -> String {
    format!("{STYLE}:{style}:{character}")
}

fn finish(JobResult { id, output, .. }: JobResult) -> Result<Vec<Request>, Text> {
    let printed = output.map_err(|reason| {
        let failure = Failure::of_status(reason.get("en"));
        failure.map_or_else(|| texts::failed(&reason), texts::failure)
    })?;
    if id != LIST {
        return Ok(Vec::new());
    }
    // It may be another program.
    let characters = parse(&printed).ok_or_else(|| texts::failure(Failure::Usage))?;
    let data = serde_json::to_string(&characters).map_err(unreadable)?;
    Ok(vec![Request::WriteData(Some(data))])
}

/// Both what the helper prints and what is kept of it.
fn parse(printed: &str) -> Option<Vec<Character>> {
    serde_json::from_str(printed).ok()
}

fn find<'a>(characters: &'a [Character], name: &str) -> Option<&'a Character> {
    characters.iter().find(|character| character.name == name)
}

fn styles_of<'a>(characters: &'a [Character], name: &str) -> Option<&'a Vec<String>> {
    Some(&find(characters, name)?.styles)
}

fn pick(characters: Option<Vec<Character>>) -> Vec<UiNode> {
    let refresh = refresh(characters.is_some(), "root");
    let characters = characters.unwrap_or_default().into_iter();
    let voices = characters.map(|Character { name, .. }| {
        let id = format!("voice:{name}");
        node(&id, Some("root"), UiKind::Text(Text::Plain(name)))
    });
    voices.chain([refresh]).collect()
}

fn set_up(settings: &[Ext], characters: &[Character]) -> Vec<UiNode> {
    let setup = Setup::of(settings);
    let note = UiKind::Text(texts::setup_note());
    let mut nodes = vec![node("note", Some("root"), note)];
    let dials = DIALS.iter();
    nodes.extend(dials.flat_map(|dial| dial.nodes("root", &[&setup.dials])));
    for character in voices_of_cast(settings, ID) {
        let styles = styles_of(characters, &character).filter(|it| !it.is_empty());
        let Some(styles) = styles else {
            continue;
        };
        if nodes.len() > MAX_SETUP_NODES {
            break;
        }
        let title = UiKind::Text(texts::styles_of(&character));
        nodes.push(node(&format!("styles:{character}"), Some("root"), title));
        nodes.extend(styles.iter().take(MAX_STYLES).flat_map(|name| {
            let level = setup.style(&character, name);
            show_level(name, slot_in_script(name, &character), level, 0.0)
        }));
    }
    if !setup.is_empty() {
        nodes.push(button(RESET, "root", texts::reset_script()));
    }
    nodes
}

fn show_level(name: &str, slot: String, value: f64, fallback: f64) -> [UiNode; 3] {
    let row = format!("row:{slot}");
    let label = UiKind::Text(texts::style_level(name, value));
    let slider = UiKind::Slider(Slider {
        slot: slot.clone(),
        value,
        fallback,
        min: 0.0,
        max: MAX_STYLE,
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

/// How the character feels in this line, which is what changes most while writing. A mix is in the Inspector.
fn choose_style(row: &Row, settings: &[Ext], characters: &[Character]) -> Option<UiNode> {
    let voice = Voice::of(row, settings).filter(|_| row.kind == RowKind::Line)?;
    let styles = styles_of(characters, &voice.character).filter(|it| !it.is_empty())?;
    let choice = |value: String, label| Choice { value, label };
    let names = styles.iter().take(MAX_STYLES);
    let options = [
        choice(OF_SCRIPT.into(), texts::style_of_script()),
        choice(NEUTRAL.into(), texts::no_style()),
    ];
    let options = options
        .into_iter()
        .chain(names.map(|name| choice(slot_of(name), Text::plain(name))));
    let options: Vec<_> = options.collect();
    let heard = voice.styles().into_iter();
    let mut heard = heard
        .filter(|(_, level)| *level > 0.0)
        .map(|(name, _)| name);
    let value = match (voice.own_styles(), heard.next(), heard.next()) {
        (None, ..) => Some(OF_SCRIPT.to_owned()),
        (Some(_), None, _) => Some(NEUTRAL.to_owned()),
        (Some(_), Some(only), None) => Some(slot_of(only)),
        _ => None,
    };
    let select = UiKind::Select(Select {
        slot: STYLE.into(),
        value: value.filter(|value| options.iter().any(|it| it.value == *value)),
        options,
    });
    Some(node(STYLE, Some("root"), select))
}

fn inspect(row: &Row, settings: &[Ext], characters: Option<Vec<Character>>) -> Vec<UiNode> {
    let of_speaker = speaker_voice(row, settings, ID);
    if row.kind == RowKind::Section || of_speaker == SpeakerVoice::Elsewhere {
        return Vec::new();
    }
    let stack = |id| node(id, Some("root"), UiKind::Stack(Direction::Row));
    let voice = Voice::of(row, settings);
    let mut nodes = vec![stack("voice-row")];
    let is_known = characters.is_some();
    let characters = characters.unwrap_or_default();
    if is_known || voice.is_some() {
        let select = select(&characters, voice.as_ref());
        nodes.push(node(CHARACTER, Some("voice-row"), select));
    }
    nodes.push(refresh(is_known, "voice-row"));
    let Some(voice) = voice else {
        return nodes;
    };
    let styles = styles_of(&characters, &voice.character)
        .into_iter()
        .flatten();
    nodes.extend(styles.take(MAX_STYLES).flat_map(|name| {
        let fallback = voice.inherited_style(name);
        show_level(name, slot_of(name), voice.style(name), fallback)
    }));
    let dials = DIALS.iter();
    nodes.extend(dials.flat_map(|dial| dial.nodes("root", &voice.levels())));
    nodes.push(stack("controls"));
    if !voice.line.dials.is_empty() || voice.own_styles().is_some() {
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

fn select(characters: &[Character], voice: Option<&Voice>) -> UiKind {
    let mut options = Vec::new();
    if voice.is_some_and(|voice| voice.line.own.is_some()) {
        options.push(Choice {
            value: OF_SPEAKER.into(),
            label: of_speaker(),
        });
    }
    let names = characters.iter().map(|it| &it.name);
    options.extend(names.map(|name| Choice {
        value: name.clone(),
        label: Text::plain(name),
    }));
    let value = voice.map(|voice| voice.character.clone());
    if let Some(value) = &value
        && options.iter().all(|option| option.value != *value)
    {
        options.push(Choice {
            value: value.clone(),
            label: texts::unknown_character(),
        });
    }
    UiKind::Select(Select {
        slot: CHARACTER.into(),
        value,
        options,
    })
}

fn refresh(is_known: bool, parent: &str) -> UiNode {
    let label = if is_known {
        texts::refresh_characters()
    } else {
        texts::load_characters()
    };
    button(LIST, parent, label)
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

fn start(command: &str, row: Option<&Row>, values: Vec<String>) -> Request {
    Request::StartJob(Job {
        id: command.into(),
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

viiiv_plugin::export!(Aivoice2);

#[cfg(test)]
mod tests;

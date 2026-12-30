mod prosody;
mod setup;
mod texts;

use serde::Serialize;
use viiiv_plugin::{
    Action, Capability, CheckCall, CheckRows, CheckedRows, Choice, CloudCall, Context, Direction,
    Event, ExtWrite, Guest, Job, JobResult, Manifest, Note, Request, Row, RowKind, RowNotes,
    Select, Shortcut, Skipped, SlotChange, SlotValue, Subject, Surface, Switch, Task, Text,
    TextField, Tier, UiKind, UiNode, View, When, button, node, unknown_action, unreadable,
};

use prosody::{Answers, Freshness, Line, Obstacle, question, wanted};
use setup::{PRESETS, Part, Setup, Style, Word};

const ID: &str = "viiiv.cloud-prosody";
const NAMESPACE: &str = "cloud-prosody";
const PATH: &str = "/v1/prosody/extract";
/// The cloud takes 64, but fewer are done sooner and can be stopped sooner.
const MAX_ITEMS: u32 = 32;

const EXTRACT: &str = "extract";
const EXTRACT_ALL: &str = "extract-all";
const CLEAR: &str = "clear";
const STYLE: &str = "style";
const OWN_STYLE: &str = "own-style";
const OWN: &str = "own";
const USE: &str = "use";
const ADD_WORD: &str = "add-word";
const REMOVE_WORD: &str = "remove-word:";
const SURFACE: &str = "surface:";
const READING: &str = "reading:";
const ACCENT: &str = "accent:";

struct CloudProsody;

impl Guest for CloudProsody {
    fn describe() -> Manifest {
        let shortcut = |name: &str, title: Text, when, surface, action: &str| Shortcut {
            name: name.into(),
            title,
            description: None,
            keys: None,
            when,
            surface,
            action: action.into(),
        };
        Manifest {
            id: ID.into(),
            version: env!("CARGO_PKG_VERSION").into(),
            tier: Tier::Official,
            namespace: NAMESPACE.into(),
            surfaces: vec![
                Surface::Inspector,
                Surface::ReviewPanel,
                Surface::SettingsPage,
            ],
            capabilities: vec![Capability::CallCloud(vec![PATH.into()])],
            shortcuts: vec![
                shortcut(
                    "extract",
                    texts::extract(),
                    When::Script,
                    Surface::ReviewPanel,
                    EXTRACT_ALL,
                ),
                shortcut(
                    "extract-line",
                    texts::extract_line(),
                    When::Line,
                    Surface::Inspector,
                    EXTRACT,
                ),
            ],
        }
    }

    fn render(view: View, context: Context) -> Vec<UiNode> {
        let setup = Setup::of(&context.settings);
        let mut nodes = vec![node("root", None, UiKind::Stack(Direction::Column))];
        match (view.surface, &view.subject) {
            (Surface::Inspector, Subject::Row(row)) if row.kind == RowKind::Line => {
                inspect(&mut nodes, row, &setup);
            }
            (Surface::ReviewPanel, _) => nodes.push(button(EXTRACT_ALL, "root", texts::extract())),
            (Surface::SettingsPage, _) => set_up(&mut nodes, &setup),
            _ => {}
        }
        nodes
    }

    fn update(event: Event, context: Context) -> Result<Vec<Request>, Text> {
        let setup = Setup::of(&context.settings);
        match event {
            Event::Action(Action { view, action }) => match view.subject {
                Subject::Row(row) => act(&row, &action, &setup),
                Subject::Script(_) => act_on_script(&action, setup),
                Subject::None => Err(unknown_action(&action)),
            },
            Event::SlotChanged(SlotChange { view, slot, value }) => match view.subject {
                Subject::Row(row) => change(&row, &slot, &value),
                Subject::Script(_) => change_setup(setup, &slot, &value),
                Subject::None => Err(unknown_action(&slot)),
            },
            Event::JobFinished(result) => finish(result, &setup),
            Event::Check(rows) => ask(&rows),
            Event::Checked(rows) => keep(rows),
            Event::Rows(_) | Event::Export(_) => Ok(Vec::new()),
        }
    }
}

fn inspect(nodes: &mut Vec<UiNode>, row: &Row, setup: &Setup) {
    let line = Line::of(row);
    choose_style(nodes, line.style.as_ref());
    if let (None, Some(style)) = (&line.style, &setup.style) {
        nodes.push(text("usual", texts::usual_style(&label_of(style))));
    }
    let freshness = line.freshness(row, setup);
    let note = match freshness {
        _ if !line.is_off && line.is_unreadable(&line.source(row, setup)) => texts::cannot_read(),
        None => texts::no_prosody(),
        Some(_) if line.is_off => texts::prosody_off(),
        Some(Freshness::Fresh) => texts::up_to_date(),
        Some(Freshness::OtherText) => texts::text_changed(),
        Some(Freshness::OtherStyle) => texts::style_changed(),
    };
    nodes.push(text("state", note));
    let has_prosody = freshness.is_some();
    if has_prosody {
        let switch = UiKind::Switch(Switch {
            slot: USE.into(),
            label: texts::use_for_voice(),
            value: !line.is_off,
        });
        nodes.push(node(USE, Some("root"), switch));
    }
    if row.text.trim().is_empty() && !has_prosody {
        return;
    }
    nodes.push(node(
        "controls",
        Some("root"),
        UiKind::Stack(Direction::Row),
    ));
    if !row.text.trim().is_empty() {
        let label = if has_prosody {
            texts::extract_again()
        } else {
            texts::extract()
        };
        nodes.push(button(EXTRACT, "controls", label));
    }
    if has_prosody {
        nodes.push(button(CLEAR, "controls", texts::clear()));
    }
}

fn choose_style(nodes: &mut Vec<UiNode>, style: Option<&Style>) {
    nodes.push(node("styles", Some("root"), UiKind::Stack(Direction::Row)));
    nodes.push(node(
        "style-label",
        Some("styles"),
        UiKind::Text(texts::style()),
    ));
    let choice = |(value, label): (&str, Text)| Choice {
        value: value.into(),
        label,
    };
    let presets = PRESETS.iter().map(|(_, value, label, _)| (*value, label()));
    let mut options: Vec<_> = presets.map(choice).collect();
    let own = match style {
        Some(Style::Own(own)) => own.as_str(),
        _ => "",
    };
    if !own.is_empty() {
        options.push(choice((OWN, texts::own_words())));
    }
    let select = UiKind::Select(Select {
        slot: STYLE.into(),
        value: style.map(|style| match preset_of(style) {
            Some((value, _)) => value.into(),
            None => OWN.into(),
        }),
        options,
    });
    nodes.push(node(STYLE, Some("styles"), select));
    nodes.push(field(
        OWN_STYLE,
        "root",
        texts::style_in_own_words(),
        own,
        texts::own_example(),
    ));
}

/// The value and the label. Nothing for own words.
fn preset_of(style: &Style) -> Option<(&'static str, Text)> {
    let (_, value, label, _) = PRESETS.iter().find(|(preset, ..)| preset == style)?;
    Some((value, label()))
}

fn label_of(style: &Style) -> Text {
    match style {
        Style::Own(own) => Text::plain(own),
        preset => preset_of(preset).map_or_else(|| Text::plain(""), |(_, label)| label),
    }
}

fn set_up(nodes: &mut Vec<UiNode>, setup: &Setup) {
    choose_style(nodes, setup.style.as_ref());
    nodes.push(text("dictionary", texts::dictionary()));
    for (id, word) in &setup.words {
        let Word {
            surface,
            reading,
            accent_nucleus,
        } = word;
        let line = format!("word:{id}");
        nodes.push(node(&line, Some("root"), UiKind::Stack(Direction::Row)));
        let accent = accent_nucleus.map(|nucleus| nucleus.to_string());
        for (part, label, value, placeholder) in [
            (
                SURFACE,
                texts::word(),
                surface.as_str(),
                texts::as_in_text(),
            ),
            (READING, texts::reading(), reading, texts::in_kana()),
            (
                ACCENT,
                texts::accent(),
                &accent.unwrap_or_default(),
                texts::automatic(),
            ),
        ] {
            nodes.push(field(
                &format!("{part}{id}"),
                &line,
                label,
                value,
                placeholder,
            ));
        }
        nodes.push(button(
            &format!("{REMOVE_WORD}{id}"),
            &line,
            texts::remove(),
        ));
    }
    nodes.push(button(ADD_WORD, "root", texts::add_word()));
}

fn text(id: &str, text: Text) -> UiNode {
    node(id, Some("root"), UiKind::Text(text))
}

fn field(slot: &str, parent: &str, label: Text, value: &str, placeholder: Text) -> UiNode {
    let field = UiKind::TextField(TextField {
        slot: slot.into(),
        label,
        value: Text::plain(value),
        placeholder,
        is_multiline: false,
    });
    node(slot, Some(parent), field)
}

fn act(row: &Row, action: &str, setup: &Setup) -> Result<Vec<Request>, Text> {
    let mut line = Line::of(row);
    match action {
        EXTRACT => {
            if row.kind == RowKind::Section || row.text.trim().is_empty() {
                return Err(texts::write_text());
            }
            let source = line.source(row, setup);
            source
                .check()
                .map_err(|reason| texts::cannot_extract(&reason.into()))?;
            let body = question([(row.id, &source)].into_iter(), setup);
            Ok(vec![send(EXTRACT, Some(row), body)])
        }
        CLEAR => {
            line.clear();
            Ok(vec![write_line(row, &line)?])
        }
        action => Err(unknown_action(action)),
    }
}

fn act_on_script(action: &str, mut setup: Setup) -> Result<Vec<Request>, Text> {
    match action {
        EXTRACT_ALL => {
            let check = Task::Check(CheckCall {
                title: texts::extracting(),
                options: to_json(&setup)?,
                rows: Vec::new(),
                max_rows: Some(MAX_ITEMS),
            });
            return Ok(vec![start(EXTRACT_ALL, None, check)]);
        }
        ADD_WORD => setup.add_word()?,
        action => {
            let id = action.strip_prefix(REMOVE_WORD);
            let id: u32 = id
                .and_then(|id| id.parse().ok())
                .ok_or_else(|| unknown_action(action))?;
            setup.words.remove(&id);
        }
    }
    write_setup(&setup)
}

fn change(row: &Row, slot: &str, value: &SlotValue) -> Result<Vec<Request>, Text> {
    let mut line = Line::of(row);
    match (slot, value) {
        (USE, SlotValue::Boolean(is_on)) => line.is_off = !is_on,
        (USE, SlotValue::Unset) => line.is_off = false,
        _ => line.style = changed_style(line.style, slot, value)?,
    }
    Ok(vec![write_line(row, &line)?])
}

fn change_setup(mut setup: Setup, slot: &str, value: &SlotValue) -> Result<Vec<Request>, Text> {
    let parts = [
        (SURFACE, Part::Surface),
        (READING, Part::Reading),
        (ACCENT, Part::Accent),
    ];
    let mut parts = parts.iter();
    let word = parts.find_map(|(name, part)| Some((slot.strip_prefix(name)?.parse().ok()?, part)));
    match (word, value) {
        (Some((id, part)), SlotValue::Text(text)) => setup.edit_word(id, part, text)?,
        _ => setup.style = changed_style(setup.style, slot, value)?,
    }
    write_setup(&setup)
}

fn changed_style(
    style: Option<Style>,
    slot: &str,
    value: &SlotValue,
) -> Result<Option<Style>, Text> {
    let is_own = matches!(style, Some(Style::Own(_)));
    match (slot, value) {
        (STYLE, SlotValue::Unset) => Ok(None),
        (STYLE, SlotValue::Text(value)) if value == OWN && is_own => Ok(style),
        (STYLE, SlotValue::Text(value)) => {
            let style = Style::preset(value).ok_or_else(texts::unknown_style)?;
            Ok(Some(style))
        }
        (OWN_STYLE, SlotValue::Text(text)) => {
            // Leaving the field empty takes back only own words.
            let preset = style.filter(|_| !is_own);
            Ok(Style::own(text)?.or(preset))
        }
        (slot, _) => Err(unknown_action(slot)),
    }
}

/// The answer about one line. The Host drops it if the line or the settings have changed since.
fn finish(JobResult { id, row, output }: JobResult, setup: &Setup) -> Result<Vec<Request>, Text> {
    let (EXTRACT, Some(row)) = (id.as_str(), row) else {
        return Ok(Vec::new());
    };
    let mut answers = answers(output)?;
    let mut line = Line::of(&row);
    let source = line.source(&row, setup);
    let failure = line.hear(&mut answers, row.id, &source).err();
    match failure {
        Some(reason) if !line.is_unreadable(&source) => return Err(reason),
        Some(_) => {}
        None => line.is_off = false,
    }
    Ok(vec![write_line(&row, &line)?, note(&row, failure)])
}

fn setup_of(options: &str) -> Result<Setup, Text> {
    serde_json::from_str(options).map_err(|_| texts::unknown_options())
}

fn ask(CheckRows { options, rows }: &CheckRows) -> Result<Vec<Request>, Text> {
    let setup = setup_of(options)?;
    let mut sources = Vec::with_capacity(rows.len());
    let mut skipped: Vec<(Obstacle, u32)> = Vec::new();
    for row in rows {
        let reason = match wanted(row, &setup) {
            Ok((_, source)) => {
                sources.push((row.id, source));
                continue;
            }
            Err(reason) => reason,
        };
        match skipped.iter_mut().find(|(known, _)| *known == reason) {
            Some((_, count)) => *count += 1,
            None => skipped.push((reason, 1)),
        }
    }
    let skipped = skipped.into_iter().map(|(reason, count)| Skipped {
        count,
        reason: reason.into(),
    });
    let mut requests: Vec<_> = skipped.map(Request::Skip).collect();
    if !sources.is_empty() {
        let items = sources.iter().map(|(id, source)| (*id, source));
        requests.push(send(EXTRACT_ALL, None, question(items, &setup)));
    }
    Ok(requests)
}

fn keep(checked: CheckedRows) -> Result<Vec<Request>, Text> {
    let CheckedRows {
        options,
        rows,
        output,
    } = checked;
    let setup = setup_of(&options)?;
    let mut answers = answers(output)?;
    let mut requests = Vec::with_capacity(rows.len() * 2);
    for row in &rows {
        let Ok((mut line, source)) = wanted(row, &setup) else {
            continue;
        };
        let failure = line.hear(&mut answers, row.id, &source).err();
        if failure.is_none() || line.is_unreadable(&source) {
            requests.push(write_line(row, &line)?);
        }
        requests.push(note(row, failure));
    }
    Ok(requests)
}

fn answers(output: Result<String, Text>) -> Result<Answers, Text> {
    let output = output.map_err(|code| explain(code.get("en")))?;
    Answers::parse(&output).ok_or_else(|| explain("unexpected_response"))
}

/// Leads a person to a line that failed, or takes back what was said about it.
fn note(row: &Row, failure: Option<Text>) -> Request {
    let note = |message| Note {
        start: 0,
        end: 0,
        message,
        replacement: None,
    };
    Request::WriteNotes(RowNotes {
        row: row.id,
        category: texts::prosody(),
        notes: failure.into_iter().map(note).collect(),
    })
}

fn send(id: &str, row: Option<&Row>, body: String) -> Request {
    let path = PATH.into();
    start(id, row, Task::SendCloud(CloudCall { path, body }))
}

fn start(id: &str, row: Option<&Row>, task: Task) -> Request {
    Request::StartJob(Job {
        id: id.into(),
        row: row.map(|row| row.id),
        task,
    })
}

fn write_line(row: &Row, line: &Line) -> Result<Request, Text> {
    let is_empty = *line == Line::default();
    let value = (!is_empty).then(|| to_json(line)).transpose()?;
    let row = Some(row.id);
    Ok(Request::WriteExt(ExtWrite { row, value }))
}

fn write_setup(setup: &Setup) -> Result<Vec<Request>, Text> {
    let value = Some(to_json(setup)?);
    Ok(vec![Request::WriteExt(ExtWrite { row: None, value })])
}

fn to_json(value: &impl Serialize) -> Result<String, Text> {
    serde_json::to_string(value).map_err(unreadable)
}

/// The code comes from the Host or the cloud.
fn explain(code: &str) -> Text {
    match code {
        "signed_out" | "session_ended" | "unauthorized" => texts::sign_in(),
        "subscription_required" => texts::needs_pro(),
        "rate_limit_exceeded" | "rate_limited" => texts::limit_reached(),
        "offline" => texts::offline(),
        "upstream_timeout" | "upstream_unavailable" => texts::is_busy(),
        code => texts::failed(code),
    }
}

viiiv_plugin::export!(CloudProsody);

#[cfg(test)]
mod tests;

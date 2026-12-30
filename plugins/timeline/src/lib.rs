mod clock;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use viiiv_plugin::{
    Action, Context, Direction, Event, Guest, Manifest, Request, Row, RowKind, Script, Shortcut,
    Slider, SlotChange, SlotValue, Subject, Surface, TextField, Tier, Time, TimeWrite, UiKind,
    UiNode, View, When, button, node,
};

const POSITION: &str = "position";
const START: &str = "start:";
const END: &str = "end:";
const START_HERE: &str = "start-here:";
const END_HERE: &str = "end-here:";

const MIN_LENGTH_MS: u32 = 60_000;
/// Room to move the position on from the last line.
const MARGIN_MS: u32 = 10_000;
const MAX_LABEL_CHARS: usize = 24;
const MAX_POSITIONS: usize = 100;

/// Where the person has stopped in each script, by its id.
#[derive(Default, Serialize, Deserialize)]
struct Data {
    positions: BTreeMap<String, u32>,
}

impl Data {
    fn of(context: &Context) -> Self {
        let data = context.data.as_deref();
        data.and_then(|data| serde_json::from_str(data).ok())
            .unwrap_or_default()
    }

    fn position(&self, script: &Script) -> u32 {
        self.positions.get(&script.id).copied().unwrap_or(0)
    }
}

struct Timeline;

impl Guest for Timeline {
    fn describe() -> Manifest {
        Manifest {
            id: "viiiv.timeline".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            tier: Tier::BuiltIn,
            namespace: "timeline".into(),
            surfaces: vec![Surface::BottomPanel],
            capabilities: Vec::new(),
            shortcuts: vec![
                shortcut("start-here", "Start line at position", "Mod+Shift+I"),
                shortcut("end-here", "End line at position", "Mod+Shift+O"),
            ],
        }
    }

    fn render(view: View, context: Context) -> Vec<UiNode> {
        let mut nodes = vec![node("root", None, UiKind::Stack(Direction::Column))];
        let Subject::Script(script) = view.subject else {
            return nodes;
        };
        let position = Data::of(&context).position(&script);
        nodes.extend(show_position(&script, position));
        for row in &script.rows {
            nodes.extend(show(row, position));
        }
        let shown = script.rows.len();
        if (shown as u64) < u64::from(script.total) {
            let note = format!("{shown} of {} lines, around the selected one", script.total);
            nodes.push(node("rest", Some("root"), UiKind::Text(note)));
        }
        nodes
    }

    fn update(event: Event, context: Context) -> Result<Vec<Request>, String> {
        match event {
            Event::Action(Action { view, action }) => {
                let script = script(view)?;
                let position = Some(Data::of(&context).position(&script));
                // A shortcut cannot name a line, so it is about the selected one.
                let action = match (action.as_str(), script.selected) {
                    ("start-here", Some(id)) => format!("{START_HERE}{id}"),
                    ("end-here", Some(id)) => format!("{END_HERE}{id}"),
                    _ => action,
                };
                if let Some(row) = find(&script, &action, START_HERE) {
                    return set(row, position, row.time.end_ms);
                }
                if let Some(row) = find(&script, &action, END_HERE) {
                    return set(row, row.time.start_ms, position);
                }
                Err(format!("unknown action: {action}"))
            }
            Event::SlotChanged(SlotChange { view, slot, value }) => {
                let script = script(view)?;
                if slot == POSITION {
                    return seek(&script, &value, Data::of(&context));
                }
                let time = || match &value {
                    SlotValue::Unset => Ok(None),
                    SlotValue::Text(text) if text.trim().is_empty() => Ok(None),
                    SlotValue::Text(text) => clock::parse(text)
                        .map(Some)
                        .ok_or("Enter a time like 1:23.456"),
                    _ => Err("Enter a time like 1:23.456"),
                };
                if let Some(row) = find(&script, &slot, START) {
                    return set(row, time()?, row.time.end_ms);
                }
                if let Some(row) = find(&script, &slot, END) {
                    return set(row, row.time.start_ms, time()?);
                }
                Err(format!("unknown input: {slot}"))
            }
            Event::Rows(_)
            | Event::JobFinished(_)
            | Event::Export(_)
            | Event::Check(_)
            | Event::Checked(_) => Ok(Vec::new()),
        }
    }
}

/// The name is also the action.
fn shortcut(name: &str, title: &str, keys: &str) -> Shortcut {
    Shortcut {
        name: name.into(),
        title: title.into(),
        description: Some("Uses the position of the Timeline".into()),
        keys: Some(keys.into()),
        when: When::Line,
        surface: Surface::BottomPanel,
        action: name.into(),
    }
}

fn script(view: View) -> Result<Script, String> {
    match view.subject {
        Subject::Script(script) => Ok(script),
        Subject::Row(_) | Subject::None => Err("Open a script first".into()),
    }
}

/// The line that a name such as `start:12` is about.
fn find<'a>(script: &'a Script, name: &str, prefix: &str) -> Option<&'a Row> {
    let id: u64 = name.strip_prefix(prefix)?.parse().ok()?;
    let mut rows = script.rows.iter();
    rows.find(|row| row.id == id && row.kind == RowKind::Line)
}

fn set(row: &Row, start_ms: Option<u32>, end_ms: Option<u32>) -> Result<Vec<Request>, String> {
    if let (Some(start), Some(end)) = (start_ms, end_ms)
        && end < start
    {
        let (start, end) = (clock::format(start), clock::format(end));
        return Err(format!(
            "The end ({end}) would come before the start ({start})"
        ));
    }
    Ok(vec![Request::WriteTime(TimeWrite {
        row: row.id,
        time: Time { start_ms, end_ms },
    })])
}

fn seek(script: &Script, value: &SlotValue, mut data: Data) -> Result<Vec<Request>, String> {
    data.positions.remove(&script.id);
    if let SlotValue::Number(position) = value {
        if data.positions.len() >= MAX_POSITIONS {
            data.positions.clear();
        }
        // Rounds NaN and what is out of range to the nearest valid position.
        let position = position.round() as u32;
        data.positions.insert(script.id.clone(), position);
    } else if !matches!(value, SlotValue::Unset) {
        return Err("This position is not valid".into());
    }
    let data = serde_json::to_string(&data).map_err(|error| error.to_string())?;
    Ok(vec![Request::WriteData(Some(data))])
}

fn show_position(script: &Script, position: u32) -> [UiNode; 3] {
    let times = script.rows.iter().map(|row| row.time);
    let ends = times.filter_map(|time| time.end_ms.or(time.start_ms));
    let last = ends.max().unwrap_or(0).max(position);
    let max = last.saturating_add(MARGIN_MS).max(MIN_LENGTH_MS);
    let slider = UiKind::Slider(Slider {
        slot: POSITION.into(),
        value: position.into(),
        fallback: 0.0,
        min: 0.0,
        max: max.into(),
    });
    [
        node("time", Some("root"), UiKind::Stack(Direction::Row)),
        node("label", Some("time"), UiKind::Text("Position".into())),
        node(POSITION, Some("time"), slider),
    ]
}

fn show(row: &Row, position: u32) -> Vec<UiNode> {
    let Row { id, time, .. } = row;
    let line = format!("row:{id}");
    let mut label: String = row.text.chars().take(MAX_LABEL_CHARS).collect();
    if row.kind == RowKind::Section {
        return vec![node(
            &line,
            Some("root"),
            UiKind::Text(format!("■ {label}")),
        )];
    }
    if label.len() < row.text.len() {
        label.push('…');
    }
    let is_heard = time.start_ms.is_some_and(|start| start <= position)
        && time.end_ms.is_some_and(|end| position < end);
    if is_heard {
        label.insert_str(0, "▶ ");
    }
    let field = |prefix: &str, label: &str, time: Option<u32>| {
        let slot = format!("{prefix}{id}");
        let field = UiKind::TextField(TextField {
            slot: slot.clone(),
            label: label.into(),
            value: time.map(clock::format).unwrap_or_default(),
            placeholder: "0:00.000".into(),
            is_multiline: false,
        });
        node(&slot, Some(&line), field)
    };
    vec![
        node(&line, Some("root"), UiKind::Stack(Direction::Row)),
        node(&format!("text:{id}"), Some(&line), UiKind::Text(label)),
        field(START, "Start", time.start_ms),
        field(END, "End", time.end_ms),
        button(&format!("{START_HERE}{id}"), &line, "Start here"),
        button(&format!("{END_HERE}{id}"), &line, "End here"),
    ]
}

viiiv_plugin::export!(Timeline);

#[cfg(test)]
mod tests;

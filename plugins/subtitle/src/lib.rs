mod cues;
mod texts;

use serde::{Deserialize, Serialize};
use viiiv_plugin::{
    Action, Choice, Context, Direction, Event, ExportCall, ExportPart, ExportRows, ExtWrite, Guest,
    Job, JobResult, Manifest, NewRow, Piece, Request, RowInsert, RowKind, Script, Shortcut,
    SlotChange, SlotValue, Subject, Surface, Switch, Task, Text, TextField, Tier, Time,
    ToggleGroup, UiKind, UiNode, View, When, button, ext_of, node, unknown_action, unknown_input,
    unreadable,
};

use cues::{Cue, Format, Parsed, parse};

const NAMESPACE: &str = "subtitle";
const EXPORT: &str = "export";
const IMPORT: &str = "import";
const DISCARD: &str = "discard";
const FORMAT: &str = "format";
const SKIP: &str = "skip";
const PASTE: &str = "paste";

/// As many as the Host inserts at once.
const MAX_CUES: usize = 10_000;
/// As much as the Host keeps for a plugin.
const MAX_DATA_BYTES: usize = 1 << 20;
const MAX_SHOWN_CHARS: usize = 20;

/// How this script is exported.
#[derive(Clone, Serialize, Deserialize)]
struct Options {
    format: Format,
    /// Leaves out lines without a time instead of refusing the export.
    skip: bool,
}

impl Options {
    fn of(context: &Context) -> Self {
        let ext = ext_of(&context.settings, NAMESPACE);
        ext.and_then(|ext| serde_json::from_str(ext).ok())
            .unwrap_or(Self {
                format: Format::Srt,
                skip: false,
            })
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Data {
    /// What was pasted into a script and waits for a confirmation.
    #[serde(default)]
    draft: Option<Draft>,
    #[serde(default)]
    result: Option<Outcome>,
}

#[derive(Serialize, Deserialize)]
struct Draft {
    script: String,
    text: String,
}

/// Of the last export.
#[derive(Serialize, Deserialize)]
struct Outcome {
    script: String,
    text: Text,
}

impl Data {
    fn of(context: &Context) -> Self {
        let data = context.data.as_deref();
        data.and_then(|data| serde_json::from_str(data).ok())
            .unwrap_or_default()
    }

    fn write(&self) -> Result<Request, Text> {
        let data = serde_json::to_string(self).map_err(unreadable)?;
        if data.len() > MAX_DATA_BYTES {
            return Err(texts::too_large());
        }
        Ok(Request::WriteData(Some(data)))
    }
}

/// What the earlier parts of an export have come to.
#[derive(Default, Serialize, Deserialize)]
struct Progress {
    script: String,
    written: u64,
    untimed: u64,
    first_untimed: String,
    /// Lines that start before the one above.
    unordered: u64,
    last_start: u32,
}

#[derive(Serialize, Deserialize)]
struct ExportOptions {
    script: String,
    options: Options,
}

struct Subtitle;

impl Guest for Subtitle {
    fn describe() -> Manifest {
        Manifest {
            id: "viiiv.subtitle".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            tier: Tier::BuiltIn,
            namespace: NAMESPACE.into(),
            surfaces: vec![Surface::ExportTarget],
            capabilities: Vec::new(),
            shortcuts: vec![Shortcut {
                name: "export".into(),
                title: texts::export_subtitles(),
                description: Some(texts::last_options()),
                keys: Some("Mod+Shift+S".into()),
                when: When::Script,
                surface: Surface::ExportTarget,
                action: EXPORT.into(),
            }],
        }
    }

    fn render(view: View, context: Context) -> Vec<UiNode> {
        let mut nodes = vec![node("root", None, UiKind::Stack(Direction::Column))];
        let Subject::Script(script) = view.subject else {
            return nodes;
        };
        let Data { draft, result } = Data::of(&context);
        nodes.extend(show_options(&Options::of(&context)));
        if let Some(result) = result.filter(|result| result.script == script.id) {
            nodes.push(node("result", Some("root"), UiKind::Text(result.text)));
        }
        match draft.filter(|draft| draft.script == script.id) {
            Some(draft) => nodes.extend(show_draft(&parse(&draft.text))),
            None => {
                let field = UiKind::TextField(TextField {
                    slot: PASTE.into(),
                    label: texts::import(),
                    value: Text::plain(""),
                    placeholder: texts::paste_here(),
                    is_multiline: true,
                });
                nodes.push(node(PASTE, Some("root"), field));
            }
        }
        nodes
    }

    fn update(event: Event, context: Context) -> Result<Vec<Request>, Text> {
        match event {
            Event::Action(Action { view, action }) => {
                let script = script(view)?;
                let mut data = Data::of(&context);
                match action.as_str() {
                    EXPORT => start(script, Options::of(&context)),
                    IMPORT => {
                        let draft = data.draft.take().filter(|draft| draft.script == script.id);
                        let draft = draft.ok_or_else(texts::paste_first)?;
                        Ok(vec![import(parse(&draft.text)), data.write()?])
                    }
                    DISCARD => {
                        data.draft = data.draft.filter(|draft| draft.script != script.id);
                        Ok(vec![data.write()?])
                    }
                    action => Err(unknown_action(action)),
                }
            }
            Event::SlotChanged(change) => {
                let SlotChange { view, slot, value } = change;
                let script = script(view)?;
                let mut options = Options::of(&context);
                match (slot.as_str(), value) {
                    (FORMAT, SlotValue::Texts(chosen)) => {
                        options.format = match chosen.first().map(String::as_str) {
                            Some("srt") => Format::Srt,
                            Some("vtt") => Format::Vtt,
                            _ => return Err(texts::choose_format()),
                        };
                        write(&options)
                    }
                    // One of the two is always chosen.
                    (FORMAT, SlotValue::Unset) => Ok(Vec::new()),
                    (SKIP, SlotValue::Boolean(skip)) => {
                        options.skip = skip;
                        write(&options)
                    }
                    (PASTE, SlotValue::Text(text)) => paste(script, text, Data::of(&context)),
                    _ => Err(unknown_input(&slot)),
                }
            }
            Event::JobFinished(result) => finish(result, Data::of(&context)),
            Event::Export(rows) => Ok(vec![Request::ExportPart(export(rows)?)]),
            Event::Rows(_) | Event::Check(_) | Event::Checked(_) => Ok(Vec::new()),
        }
    }
}

fn script(view: View) -> Result<Script, Text> {
    match view.subject {
        Subject::Script(script) => Ok(script),
        Subject::Row(_) | Subject::None => Err(texts::open_script()),
    }
}

fn show_options(options: &Options) -> [UiNode; 3] {
    let choice = |format: Format| Choice {
        value: format.extension().into(),
        label: Text::plain(format.name()),
    };
    let format = UiKind::ToggleGroup(ToggleGroup {
        slot: FORMAT.into(),
        label: texts::format(),
        values: vec![options.format.extension().into()],
        options: vec![choice(Format::Srt), choice(Format::Vtt)],
        is_multiple: false,
    });
    let skip = UiKind::Switch(Switch {
        slot: SKIP.into(),
        label: texts::skip(),
        value: options.skip,
    });
    [
        node(FORMAT, Some("root"), format),
        node(SKIP, Some("root"), skip),
        button(EXPORT, "root", texts::export(options.format.name())),
    ]
}

fn show_draft(Parsed { cues, unread }: &Parsed) -> Vec<UiNode> {
    let note = texts::importable(cues.len() as u64, *unread as u64);
    let mut nodes = vec![
        node("draft", Some("root"), UiKind::Text(note)),
        node("confirm", Some("root"), UiKind::Stack(Direction::Row)),
    ];
    if !cues.is_empty() {
        nodes.push(button(IMPORT, "confirm", texts::add()));
    }
    nodes.push(button(DISCARD, "confirm", texts::cancel()));
    nodes
}

fn write(options: &Options) -> Result<Vec<Request>, Text> {
    let value = serde_json::to_string(options).map_err(unreadable)?;
    let value = Some(value);
    Ok(vec![Request::WriteExt(ExtWrite { row: None, value })])
}

fn paste(script: Script, text: String, mut data: Data) -> Result<Vec<Request>, Text> {
    if text.trim().is_empty() {
        return Ok(Vec::new());
    }
    match parse(&text).cues.len() {
        0 => return Err(texts::nothing_found()),
        count if count > MAX_CUES => {
            return Err(texts::too_many(count, MAX_CUES));
        }
        _ => {}
    }
    let script = script.id;
    data.draft = Some(Draft { script, text });
    Ok(vec![data.write()?])
}

fn import(Parsed { cues, .. }: Parsed) -> Request {
    let row = |Cue { start, end, text }| NewRow {
        kind: RowKind::Line,
        text,
        time: Time {
            start_ms: Some(start),
            end_ms: Some(end),
        },
    };
    Request::InsertRows(RowInsert {
        after: None,
        rows: cues.into_iter().map(row).collect(),
    })
}

fn start(script: Script, options: Options) -> Result<Vec<Request>, Text> {
    let file = format!("{}.{}", script.name, options.format.extension());
    let script = script.id;
    let options = serde_json::to_string(&ExportOptions { script, options });
    Ok(vec![Request::StartJob(Job {
        // The result names no file otherwise.
        id: file.clone(),
        row: None,
        task: Task::Export(ExportCall {
            file,
            options: options.map_err(unreadable)?,
        }),
    })])
}

fn export(step: ExportRows) -> Result<ExportPart, Text> {
    let options: ExportOptions = serde_json::from_str(&step.options).map_err(unreadable)?;
    let ExportOptions { script, options } = options;
    let is_first = step.state.is_none();
    let mut progress: Progress = match &step.state {
        Some(state) => serde_json::from_str(state).map_err(unreadable)?,
        None => Progress {
            script,
            ..Progress::default()
        },
    };
    let mut text = String::new();
    if is_first {
        text.push_str(options.format.header());
    }
    for row in step.rows.into_iter().map(|row| row.row) {
        if row.kind == RowKind::Section || row.text.trim().is_empty() {
            continue;
        }
        let (Some(start), Some(end)) = (row.time.start_ms, row.time.end_ms) else {
            if progress.untimed == 0 {
                progress.first_untimed = row.text.chars().take(MAX_SHOWN_CHARS).collect();
            }
            progress.untimed += 1;
            continue;
        };
        progress.written += 1;
        progress.unordered += u64::from(start < progress.last_start);
        progress.last_start = start;
        let text_of_row = row.text;
        let cue = Cue {
            start,
            end,
            text: text_of_row,
        };
        options.format.write(&mut text, progress.written, &cue);
    }
    if step.is_last {
        let Progress {
            written,
            untimed,
            first_untimed,
            ..
        } = &progress;
        if *untimed > 0 && !options.skip {
            return Err(texts::untimed(*untimed, first_untimed));
        }
        if *written == 0 {
            return Err(texts::no_lines());
        }
    }
    let state = serde_json::to_string(&progress).map_err(unreadable)?;
    Ok(ExportPart {
        pieces: vec![Piece::Text(text)],
        state: Some(state),
        head: Vec::new(),
    })
}

fn finish(JobResult { id, output, .. }: JobResult, mut data: Data) -> Result<Vec<Request>, Text> {
    let progress: Progress = serde_json::from_str(&output?).map_err(|_| texts::bad_result())?;
    let Progress {
        written,
        untimed,
        unordered,
        ..
    } = progress;
    let text = texts::exported(&id, written, untimed, unordered);
    let script = progress.script;
    data.result = Some(Outcome { script, text });
    Ok(vec![data.write()?])
}

viiiv_plugin::export!(Subtitle);

#[cfg(test)]
mod tests;

mod signer;

use std::fmt;
use std::path::Path;

use viiiv_core::{
    ClientId, Durability, Edit, ExtValue, FieldEdit, Kind, NewRow, RowId, Script, Time,
};
use viiiv_plugin_host::{
    Answer, Audio, CheckStep, Error, Event, ExportStep, Failure, Folders, Grant, Installed, Limits,
    Manifest, Plugin, Reply, Result, Runtime, Scope, SlotValue, Surface, Switch, Text, TextField,
    Tier, ToggleGroup, UiKind, UiTree, View, Voice,
};
use wit_component::ComponentEncoder;

pub use signer::Signer;

const TEXT_SAMPLES: [&str; 5] = [
    "",
    "0:01.5",
    "\0\u{202e}👩‍👩‍👧",
    "1\n00:00:01,000 --> 00:00:02,000\n台詞\n",
    "WEBVTT\n\n99:99:99.999 --> x\n",
];
/// In the form of those that the Host makes.
const SCRIPT_ID: &str = "n4bQgYhMfWWaL-qgxVrQFaO_TxsrC4Is0V1sFbDwCgg";
const JSON_SAMPLES: [&str; 6] = ["null", "0", "\"\"", "[]", "{}", r#"{"unknown":[{}]}"#];

/// Turns the module that cargo builds for `wasm32-unknown-unknown` into a component.
pub fn pack(module: &[u8]) -> Result<Vec<u8>> {
    ComponentEncoder::default()
        .validate(true)
        .module(module)
        .and_then(|mut encoder| encoder.encode())
        .map_err(|error| Error::InvalidComponent(format!("{error:#}")))
}

pub struct Report {
    pub manifest: Manifest,
    pub calls: usize,
    pub violations: Vec<Violation>,
}

pub struct Violation {
    pub call: String,
    pub error: Error,
}

impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.call, self.error)
    }
}

/// Calls the plugin on sample rows with every capability refused.
/// An error means that the plugin cannot be installed at all.
pub fn check(component: &Path, source: Tier) -> Result<Report> {
    let work = tempfile::tempdir()?;
    let dir = work.path();
    let runtime = Runtime::open(&dir.join("cache"), Limits::default())?;
    let installed = runtime.inspect(component, source)?;
    let script = Script::create(&dir.join("script"), Durability::ProcessCrash)?;
    let folders = Folders {
        project: dir.to_owned(),
        plugin_data: dir.join("data"),
        work: dir.join("work"),
    };
    let mut check = Check {
        plugin: runtime.load(
            &installed,
            Grant::default(),
            folders.clone(),
            SCRIPT_ID.into(),
        )?,
        runtime: &runtime,
        installed: &installed,
        folders,
        script,
        calls: 0,
        violations: Vec::new(),
    };
    check.run()?;
    Ok(Report {
        calls: check.calls,
        violations: check.violations,
        manifest: installed.manifest().clone(),
    })
}

struct Check<'a> {
    runtime: &'a Runtime,
    installed: &'a Installed,
    folders: Folders,
    plugin: Plugin,
    script: Script,
    calls: usize,
    violations: Vec<Violation>,
}

impl Check<'_> {
    fn run(&mut self) -> Result<()> {
        let ns = &self.installed.manifest().namespace;
        let row = |kind, text: &str, ext: Option<&str>| NewRow {
            kind,
            text: text.into(),
            time: Time::default(),
            ext: ext
                .map(|json| ExtValue::parse(json.to_owned()).map(|value| (ns.clone(), value)))
                .into_iter()
                .flatten()
                .collect(),
        };
        let mut rows = vec![
            row(Kind::Line, "", None),
            row(Kind::Line, "こんにちは、👩‍👩‍👧 e\u{301}\0\n\u{202e}", None),
            row(Kind::Line, &"長い台詞".repeat(2_500), None),
            row(Kind::Section, "第一章", None),
        ];
        rows.extend(JSON_SAMPLES.map(|json| row(Kind::Line, "台詞", Some(json))));
        self.script
            .edit(&author(), vec![Edit::Insert { after: None, rows }])?;
        let ids: Vec<_> = self.script.rows().iter().map(|row| row.id).collect();
        let timed = FieldEdit::SetTime {
            id: ids[1],
            time: Time::new(Some(1_000), Some(2_500))?,
        };
        self.script.edit(&author(), vec![Edit::Field(timed)])?;

        let surfaces: Vec<_> = self.installed.manifest().surfaces.iter().copied().collect();
        for json in JSON_SAMPLES {
            let value = ExtValue::parse(json.to_owned()).map_err(std::io::Error::from)?;
            self.plugin.write_data(Some(value.clone()))?;
            let setting = FieldEdit::SetExt {
                id: RowId::SCRIPT,
                ns: self.installed.manifest().namespace.clone(),
                value,
            };
            self.script.edit(&author(), vec![Edit::Field(setting)])?;
            for surface in &surfaces {
                let row = Some(ids[0]);
                self.render(View {
                    surface: *surface,
                    row,
                })?;
            }
        }

        for surface in surfaces {
            for view in views(surface, &ids, &self.script) {
                self.try_view(view)?;
            }
        }
        for shortcut in &self.installed.manifest().shortcuts {
            for view in views(shortcut.surface, &ids, &self.script) {
                let action = shortcut.action.clone();
                self.update(Event::Action { view, action })?;
            }
        }
        self.export(&ids)?;
        self.review(&ids)?;
        for output in [Ok(String::new()), Err(Text::Plain("failed".to_owned()))] {
            for row in [None, self.script.rows().last()] {
                let (id, output) = ("\0unknown".to_owned(), output.clone());
                self.update(Event::JobFinished { id, row, output })?;
            }
        }
        Ok(())
    }

    fn try_view(&mut self, view: View) -> Result<()> {
        if let Some(tree) = self.render(view)? {
            for event in events(view, &tree) {
                self.update(event)?;
                self.render(view)?;
            }
        }
        let action = "\0unknown".to_owned();
        self.update(Event::Action { view, action })?;
        let slot = "\0unknown".to_owned();
        let value = SlotValue::Number(f64::NAN);
        self.update(Event::SlotChanged { view, slot, value })
    }

    /// Goes through the script in two steps, with options that the plugin may never have written.
    fn export(&mut self, ids: &[RowId]) -> Result<()> {
        if !self
            .installed
            .manifest()
            .surfaces
            .contains(&Surface::ExportTarget)
        {
            return Ok(());
        }
        let (first, last) = ids.split_at(ids.len() / 2);
        for options in JSON_SAMPLES {
            let mut state = None;
            for (ids, is_last) in [(first, false), (last, true)] {
                let rows = ids.iter().map(|id| (*id, Voice::None)).collect();
                let event = Event::Export(ExportStep {
                    options: options.to_owned(),
                    state,
                    rows,
                    is_last,
                });
                let answer = self.plugin.update(&self.script, event)?;
                let Some(reply) = self.settle(|| format!("export with {options}"), answer)? else {
                    break;
                };
                state = reply.part.and_then(|part| part.state);
            }
        }
        Ok(())
    }

    /// Any plugin can get these, with options that it may never have written.
    fn review(&mut self, ids: &[RowId]) -> Result<()> {
        for options in JSON_SAMPLES {
            let step = CheckStep {
                options: options.to_owned(),
                rows: ids.to_vec(),
            };
            self.update(Event::Check(step.clone()))?;
            for output in JSON_SAMPLES.map(|json| Ok(json.to_owned())) {
                self.update(Event::Checked(step.clone(), output))?;
            }
            self.update(Event::Checked(step, Err(Text::Plain("failed".to_owned()))))?;
        }
        Ok(())
    }

    fn render(&mut self, view: View) -> Result<Option<UiTree>> {
        let answer = self.plugin.render(&self.script, view)?;
        self.settle(|| format!("render {view:?}"), answer)
    }

    fn update(&mut self, event: Event) -> Result<()> {
        let mut pending = vec![event];
        while let Some(event) = pending.pop() {
            let is_answer = matches!(event, Event::Rows(_));
            let call = format!("update {event:?}");
            let answer = self.plugin.update(&self.script, event)?;
            let Some(Reply {
                edits, data, reads, ..
            }) = self.settle(|| call.clone(), answer)?
            else {
                continue;
            };
            if !edits.is_empty() {
                self.script.edit(&author(), edits)?;
            }
            if let Some(data) = data {
                self.plugin.write_data(data)?;
            }
            if !is_answer {
                pending.extend(reads.into_iter().map(Event::Rows));
            }
        }
        Ok(())
    }

    fn settle<T>(&mut self, call: impl Fn() -> String, answer: Answer<T>) -> Result<Option<T>> {
        self.calls += 1;
        let result = answer.recv().unwrap_or(Err(Error::Failed(Failure::Trap)));
        let error = match result {
            Ok(value) => return Ok(Some(value)),
            Err(Error::Refused(_) | Error::Unapproved(_)) => return Ok(None),
            Err(error) => error,
        };
        if matches!(error, Error::Failed(_)) {
            let folders = self.folders.clone();
            self.plugin =
                self.runtime
                    .load(self.installed, Grant::default(), folders, SCRIPT_ID.into())?;
        }
        let call = call();
        self.violations.push(Violation { call, error });
        Ok(None)
    }
}

fn author() -> ClientId {
    "check".to_owned().into()
}

fn views(surface: Surface, ids: &[RowId], script: &Script) -> Vec<View> {
    let is_taken = |id: &&RowId| {
        let row = script.rows().get(**id);
        row.is_some_and(|row| surface.takes(row.kind))
    };
    let view = |row| View { surface, row };
    match surface.scope() {
        Scope::Line | Scope::Row => {
            let ids = ids.iter().filter(is_taken);
            ids.map(|id| view(Some(*id))).collect()
        }
        Scope::Script | Scope::Any => vec![view(None), view(ids.last().copied())],
        Scope::Pc => vec![view(None)],
    }
}

fn events(view: View, tree: &UiTree) -> Vec<Event> {
    let mut events = Vec::new();
    for node in tree.nodes() {
        let mut change = |slot: &str, value| {
            events.push(Event::SlotChanged {
                view,
                slot: slot.to_owned(),
                value,
            });
        };
        let (slot, values) = match &node.kind {
            UiKind::Stack { .. } | UiKind::Text { .. } => continue,
            UiKind::Select(select) => {
                let ends = [select.options.first(), select.options.last()];
                for option in ends.into_iter().flatten() {
                    change(&select.slot, SlotValue::Text(option.value.clone()));
                }
                change(&select.slot, SlotValue::Text("\0unknown".to_owned()));
                change(&select.slot, SlotValue::Unset);
                continue;
            }
            UiKind::Button { action, .. } | UiKind::Audio(Audio { action, .. }) => {
                let action = action.clone();
                events.push(Event::Action { view, action });
                continue;
            }
            UiKind::Switch(Switch { slot, value, .. }) => {
                for value in [!value, *value] {
                    change(slot, SlotValue::Boolean(value));
                }
                continue;
            }
            UiKind::ToggleGroup(ToggleGroup { slot, options, .. }) => {
                for option in options {
                    change(slot, SlotValue::Texts(vec![option.value.clone()]));
                }
                change(slot, SlotValue::Texts(vec!["\0unknown".to_owned()]));
                change(slot, SlotValue::Unset);
                continue;
            }
            UiKind::TextField(TextField { slot, .. }) => {
                for text in TEXT_SAMPLES {
                    change(slot, SlotValue::Text(text.to_owned()));
                }
                continue;
            }
            UiKind::Slider(slider) => {
                let values = [slider.min, slider.max].map(SlotValue::Number);
                (&slider.slot, values)
            }
            UiKind::Canvas(canvas) => {
                let bars = |value| SlotValue::Numbers(vec![value; canvas.labels.len()]);
                (&canvas.slot, [canvas.min, canvas.max].map(bars))
            }
        };
        for value in values.into_iter().chain([SlotValue::Unset]) {
            change(slot, value);
        }
    }
    events
}

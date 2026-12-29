use std::fmt;
use std::path::Path;

use viiiv_core::{
    ClientId, Durability, Edit, ExtValue, FieldEdit, Kind, NewRow, RowId, Script, Time,
};
use viiiv_plugin_host::{
    Answer, Audio, Error, Event, Failure, Folders, Grant, Installed, Limits, Manifest, Plugin,
    Reply, Result, Runtime, SlotValue, Tier, UiKind, UiTree,
};
use wit_component::ComponentEncoder;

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
        plugin: runtime.load(&installed, Grant::default(), folders.clone())?,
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
        for data in JSON_SAMPLES {
            let data = ExtValue::parse(data.to_owned()).map_err(std::io::Error::from)?;
            self.plugin.write_data(Some(data))?;
            self.render(ids[0])?;
        }

        for id in ids {
            if let Some(tree) = self.render(id)? {
                for event in events(id, &tree) {
                    self.update(event)?;
                    self.render(id)?;
                }
            }
            let action = "\0unknown".to_owned();
            self.update(Event::Action { row: id, action })?;
            let slot = "\0unknown".to_owned();
            let value = SlotValue::Number(f64::NAN);
            self.update(Event::SlotChanged {
                row: id,
                slot,
                value,
            })?;
        }
        for output in [Ok(String::new()), Err("failed".to_owned())] {
            for row in [None, self.script.rows().last()] {
                let (id, output) = ("\0unknown".to_owned(), output.clone());
                self.update(Event::JobFinished { id, row, output })?;
            }
        }
        Ok(())
    }

    fn render(&mut self, id: RowId) -> Result<Option<UiTree>> {
        let answer = self.plugin.render(&self.script, id)?;
        self.settle(|| format!("render row {id}"), answer)
    }

    fn update(&mut self, event: Event) -> Result<()> {
        let mut pending = vec![event];
        while let Some(event) = pending.pop() {
            let is_answer = matches!(event, Event::Rows(_));
            let call = format!("update {event:?}");
            let answer = self.plugin.update(&self.script, event)?;
            let Some(Reply {
                writes,
                data,
                reads,
                ..
            }) = self.settle(|| call.clone(), answer)?
            else {
                continue;
            };
            if !writes.is_empty() {
                let edits = writes.into_iter().map(|w| Edit::Field(FieldEdit::from(w)));
                self.script.edit(&author(), edits.collect())?;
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
            self.plugin = self
                .runtime
                .load(self.installed, Grant::default(), folders)?;
        }
        let call = call();
        self.violations.push(Violation { call, error });
        Ok(None)
    }
}

fn author() -> ClientId {
    "check".to_owned().into()
}

fn events(row: RowId, tree: &UiTree) -> Vec<Event> {
    let mut events = Vec::new();
    for node in tree.nodes() {
        let mut change = |slot: &str, value| {
            events.push(Event::SlotChanged {
                row,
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
                events.push(Event::Action { row, action });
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

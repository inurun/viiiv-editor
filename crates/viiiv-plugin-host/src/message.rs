use std::sync::Arc;

use serde::Deserialize;
use viiiv_core::{
    Edit, Ext, ExtValue, FieldEdit, Kind, Namespace, NewRow, RowId, Rows, Script, Time,
};

use crate::bindings::exports::viiiv::plugin::api;
use crate::command::{CommandCall, Programs};
use crate::error::{Error, Result};
use crate::export::{Export, ExportPart, ExportStep, Piece, Voice};
use crate::folder::{Folders, Place, is_portable_name};
use crate::http::{Endpoint, HttpCall};
use crate::job::{CloudCall, Job, Task};
use crate::manifest::{Capability, Command, Folder, Manifest};
use crate::note::{Check, CheckStep, RowNotes, Skipped};
use crate::samples::Conversion;
use crate::settings::Grant;
use crate::surface::{Scope, Surface, View};
use crate::text::Text;

const MAX_WRITES: usize = 1_000;
const MAX_NEW_ROWS: usize = 10_000;
const MAX_ROWS: usize = 1_000;
const MAX_JOBS: usize = 16;
const MAX_NOTES: usize = 4_000;
const MAX_INPUT_BYTES: usize = 4 << 20;
/// Rows that a view of the script has before and after the one where the person is.
const ROWS_BEFORE: usize = 25;
const ROWS_AFTER: usize = 24;
pub(crate) const MAX_DATA_BYTES: usize = 1 << 20;

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum SlotValue {
    Unset,
    Boolean(bool),
    Number(f64),
    Numbers(Vec<f64>),
    Text(String),
    Texts(Vec<String>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RowRange {
    around: RowId,
    before: usize,
    after: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Action {
        view: View,
        action: String,
    },
    SlotChanged {
        view: View,
        slot: String,
        value: SlotValue,
    },
    /// Answers `Reply::reads`.
    Rows(RowRange),
    /// Answers `Reply::jobs` with the result of `Job::run`. Send it only while the row is as it was when the job started.
    JobFinished {
        id: String,
        row: Option<RowId>,
        output: std::result::Result<String, Text>,
    },
    /// Asks for `Reply::part`.
    Export(ExportStep),
    /// Asks for one of `Reply::jobs` or none.
    Check(CheckStep),
    /// Asks for `Reply::notes` and `Reply::edits`, which are only about the ext of its rows.
    Checked(CheckStep, std::result::Result<String, Text>),
}

impl Event {
    pub(crate) fn voices(&self) -> Vec<(RowId, Voice)> {
        match self {
            Self::Export(step) => step.rows.clone(),
            _ => Vec::new(),
        }
    }
}

/// What a plugin was given. An answer to it must not touch a script that has moved on.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Seen {
    rows: Vec<api::Row>,
    settings: Option<Vec<api::Ext>>,
}

impl Seen {
    fn of(event: api::Event, context: api::Context) -> Self {
        let rows = match event {
            api::Event::Action(api::Action { view, .. })
            | api::Event::SlotChanged(api::SlotChange { view, .. }) => match view.subject {
                api::Subject::Row(row) => vec![row],
                api::Subject::Script(script) => script.rows,
                api::Subject::None => Vec::new(),
            },
            api::Event::Rows(rows) => rows,
            api::Event::JobFinished(event) => event.row.into_iter().collect(),
            api::Event::Export(event) => event.rows.into_iter().map(|row| row.row).collect(),
            api::Event::Check(event) => event.rows,
            api::Event::Checked(event) => event.rows,
        };
        Self {
            rows,
            settings: Some(context.settings),
        }
    }

    fn check(&self, id: u64) -> Result<RowId> {
        self.row(id).map(|row| RowId(row.id))
    }

    fn row(&self, id: u64) -> Result<&api::Row> {
        if let Some(row) = self.rows.iter().find(|row| row.id == id) {
            return Ok(row);
        }
        let reason = format!("row {id} did not come with the event");
        Err(Error::InvalidRequest(reason))
    }
}

/// How much one call may still be given.
pub(crate) struct Budget(usize);

impl Default for Budget {
    fn default() -> Self {
        Self(MAX_INPUT_BYTES)
    }
}

impl Budget {
    fn spend(&mut self, bytes: usize) -> Result<()> {
        self.0 = self.0.checked_sub(bytes).ok_or(Error::InputTooLarge)?;
        Ok(())
    }
}

#[derive(Debug, Default)]
pub struct Reply {
    /// Check with `Plugin::is_current` before performing anything.
    pub seen: Seen,
    /// To be committed at once. Rows without a place go to the end of the script.
    pub edits: Vec<Edit>,
    /// The new plugin data, if it changes.
    pub data: Option<Option<ExtValue>>,
    pub reads: Vec<RowRange>,
    pub jobs: Vec<Job>,
    pub part: Option<ExportPart>,
    pub notes: Vec<RowNotes>,
    pub skipped: Vec<Skipped>,
}

/// What one loaded plugin may see and do.
pub(crate) struct Access {
    pub(crate) manifest: Manifest,
    pub(crate) grant: Grant,
    pub(crate) folders: Folders,
    pub(crate) script_id: String,
    pub(crate) programs: Arc<Programs>,
}

impl Access {
    pub(crate) fn place(&self, folder: Folder) -> Place {
        let scope = self.grant.scope(&self.manifest);
        self.folders
            .place(folder, &self.manifest.id, scope.as_deref())
    }

    pub(crate) fn view(
        &self,
        budget: &mut Budget,
        script: &Script,
        view: View,
    ) -> Result<api::View> {
        let View { surface, row } = view;
        if !self.manifest.surfaces.contains(&surface) {
            return Err(Error::NoView);
        }
        let subject = match (surface.scope(), row) {
            (Scope::Line | Scope::Row | Scope::Any, Some(id)) => {
                let kind = script.rows().get(id).map(|row| row.kind);
                if kind.is_some_and(|kind| !surface.takes(kind)) {
                    return Err(Error::NoView);
                }
                api::Subject::Row(self.row(budget, script, id)?)
            }
            (Scope::Line | Scope::Row, None) => return Err(Error::NoView),
            (Scope::Pc, _) => api::Subject::None,
            (Scope::Script | Scope::Any, _) => {
                api::Subject::Script(self.script(budget, script, row)?)
            }
        };
        Ok(api::View {
            surface: surface.into(),
            subject,
        })
    }

    fn script(
        &self,
        budget: &mut Budget,
        script: &Script,
        around: Option<RowId>,
    ) -> Result<api::Script> {
        let rows = script.rows();
        // The person may be at a row that was deleted a moment ago.
        let around = around.filter(|id| rows.contains(*id));
        let first = || rows.iter().next().map(|row| row.id);
        let range = around.or_else(first).map(|around| RowRange {
            around,
            before: ROWS_BEFORE,
            after: ROWS_AFTER,
        });
        let selected = around.map(|id| id.0);
        let ids = range.map(|range| range.ids(rows)).unwrap_or_default();
        let near = ids.into_iter().map(|id| self.row(budget, script, id));
        let name = script.dir().file_name().unwrap_or_default();
        Ok(api::Script {
            id: self.script_id.clone(),
            name: name.to_string_lossy().into_owned(),
            total: u32::try_from(rows.len()).unwrap_or(u32::MAX),
            rows: near.collect::<Result<_>>()?,
            selected,
        })
    }

    fn row(&self, budget: &mut Budget, script: &Script, id: RowId) -> Result<api::Row> {
        let missing = viiiv_core::Error::MissingRow(id);
        let row = script.rows().get(id).ok_or(missing)?;
        budget.spend(row.text.len())?;
        Ok(api::Row {
            id: id.0,
            kind: match row.kind {
                Kind::Line => api::RowKind::Line,
                Kind::Section => api::RowKind::Section,
            },
            text: row.text.to_string(),
            time: api::Time {
                start_ms: row.time.start_ms(),
                end_ms: row.time.end_ms(),
            },
            ext: self.ext(budget, script, id, self.readable())?,
        })
    }

    fn rows(&self, budget: &mut Budget, script: &Script, ids: Vec<RowId>) -> Result<Vec<api::Row>> {
        let rows = ids.into_iter().map(|id| self.row(budget, script, id));
        rows.collect()
    }

    pub(crate) fn settings(&self, budget: &mut Budget, script: &Script) -> Result<Vec<api::Ext>> {
        if self.grant.approved.contains(&Capability::ManageSettings) {
            return self.ext(budget, script, RowId::SCRIPT, script.namespaces());
        }
        self.ext(budget, script, RowId::SCRIPT, self.readable())
    }

    /// The own namespace and the approved others.
    fn readable(&self) -> impl Iterator<Item = &Namespace> {
        let own = &self.manifest.namespace;
        let approved = self.grant.approved.iter();
        let approved = approved.filter_map(move |capability| match capability {
            Capability::ReadExt(ns) if ns != own => Some(ns),
            _ => None,
        });
        std::iter::once(own).chain(approved)
    }

    fn ext<'a>(
        &self,
        budget: &mut Budget,
        script: &Script,
        id: RowId,
        namespaces: impl Iterator<Item = &'a Namespace>,
    ) -> Result<Vec<api::Ext>> {
        let mut found = Vec::new();
        for ns in namespaces {
            if let Some(Ext { auto, value }) = script.ext(id, ns)? {
                budget.spend(value.as_json().len())?;
                found.push(api::Ext {
                    namespace: ns.as_str().to_owned(),
                    auto,
                    value: value.as_json().to_owned(),
                });
            }
        }
        Ok(found)
    }

    pub(crate) fn event(
        &self,
        budget: &mut Budget,
        script: &Script,
        event: Event,
    ) -> Result<api::Event> {
        Ok(match event {
            Event::Action { view, action } => api::Event::Action(api::Action {
                view: self.view(budget, script, view)?,
                action,
            }),
            Event::SlotChanged { view, slot, value } => api::Event::SlotChanged(api::SlotChange {
                view: self.view(budget, script, view)?,
                slot,
                value: match value {
                    SlotValue::Unset => api::SlotValue::Unset,
                    SlotValue::Boolean(value) => api::SlotValue::Boolean(value),
                    SlotValue::Number(number) => api::SlotValue::Number(number),
                    SlotValue::Numbers(numbers) => api::SlotValue::Numbers(numbers),
                    SlotValue::Text(text) => api::SlotValue::Text(text),
                    SlotValue::Texts(texts) => api::SlotValue::Texts(texts),
                },
            }),
            Event::Rows(range) => {
                api::Event::Rows(self.rows(budget, script, range.ids(script.rows()))?)
            }
            Event::JobFinished { id, row, output } => {
                let row = row.map(|row| self.row(budget, script, row)).transpose()?;
                let output = output.map_err(Into::into);
                api::Event::JobFinished(api::JobResult { id, row, output })
            }
            Event::Export(step) => {
                let row = |(id, voice)| {
                    Ok(api::ExportRow {
                        row: self.row(budget, script, id)?,
                        voice: match voice {
                            Voice::None => api::Voice::None,
                            Voice::Missing => api::Voice::Missing,
                            Voice::Ready(file) => api::Voice::Ready(api::VoiceFile {
                                name: file.name,
                                size: file.size,
                                head: file.head,
                            }),
                        },
                    })
                };
                let rows = step.rows.into_iter().map(row).collect::<Result<_>>()?;
                api::Event::Export(api::ExportRows {
                    options: step.options,
                    state: step.state,
                    rows,
                    is_last: step.is_last,
                })
            }
            Event::Check(CheckStep { options, rows }) => {
                let rows = self.rows(budget, script, rows)?;
                api::Event::Check(api::CheckRows { options, rows })
            }
            Event::Checked(CheckStep { options, rows }, output) => {
                let rows = self.rows(budget, script, rows)?;
                api::Event::Checked(api::CheckedRows {
                    options,
                    rows,
                    output: output.map_err(Into::into),
                })
            }
        })
    }

    pub(crate) fn see(&self, script: &Script, row: Option<RowId>) -> Result<Seen> {
        let Some(row) = row else {
            return Ok(Seen::default());
        };
        let mut budget = Budget::default();
        Ok(Seen {
            rows: vec![self.row(&mut budget, script, row)?],
            settings: Some(self.settings(&mut budget, script)?),
        })
    }

    pub(crate) fn is_current(&self, script: &Script, seen: &Seen) -> bool {
        self.unchanged(script, seen).count() == seen.rows.len()
            && seen.settings.as_ref().is_none_or(|settings| {
                let current = self.settings(&mut Budget::default(), script);
                current.is_ok_and(|current| current == *settings)
            })
    }

    /// The rows of `seen` that are still the same.
    pub(crate) fn unchanged(&self, script: &Script, seen: &Seen) -> impl Iterator<Item = RowId> {
        let mut budget = Budget::default();
        seen.rows.iter().filter_map(move |row| {
            let current = self.row(&mut budget, script, RowId(row.id));
            current
                .is_ok_and(|current| current == *row)
                .then_some(RowId(row.id))
        })
    }

    pub(crate) fn reply(
        &self,
        event: api::Event,
        context: api::Context,
        voices: &[(RowId, Voice)],
        requests: Vec<api::Request>,
    ) -> Result<Reply> {
        let last_step = match &event {
            api::Event::Export(step) => Some(step.is_last),
            _ => None,
        };
        let is_check = matches!(event, api::Event::Check(_));
        let is_checked = matches!(event, api::Event::Checked(_));
        let count = requests.len();
        let mut new_rows = 0;
        let mut noted = 0;
        let mut row_exts = 0;
        let mut reply = Reply {
            seen: Seen::of(event, context),
            ..Reply::default()
        };
        for request in requests {
            match request {
                api::Request::WriteExt(api::ExtWrite { row, value }) => {
                    let id = row.map(|row| reply.seen.check(row)).transpose()?;
                    row_exts += usize::from(id.is_some());
                    let id = id.unwrap_or(RowId::SCRIPT);
                    let ns = self.manifest.namespace.clone();
                    reply.edits.push(write(id, ns, value)?);
                }
                api::Request::WriteTime(api::TimeWrite { row, time }) => {
                    let id = reply.seen.check(row)?;
                    let time = to_time(time)?;
                    let edit = FieldEdit::SetTime { id, time };
                    reply.edits.push(Edit::Field(edit));
                }
                api::Request::InsertRows(api::RowInsert { after, rows }) => {
                    let after = after.map(|row| reply.seen.check(row)).transpose()?;
                    new_rows += rows.len();
                    let rows = rows.into_iter().map(|row| {
                        Ok(NewRow {
                            kind: match row.kind {
                                api::RowKind::Line => Kind::Line,
                                api::RowKind::Section => Kind::Section,
                            },
                            text: row.text.into(),
                            time: to_time(row.time)?,
                            ext: Vec::new(),
                        })
                    });
                    let rows = rows.collect::<Result<_>>()?;
                    reply.edits.push(Edit::Insert { after, rows });
                }
                api::Request::WriteSettings(settings) => {
                    self.require(&Capability::ManageSettings)?;
                    for api::Setting { namespace, value } in settings {
                        let ns = Namespace::try_from(namespace).map_err(invalid)?;
                        reply.edits.push(write(RowId::SCRIPT, ns, value)?);
                    }
                }
                api::Request::WriteData(value) => {
                    if value.as_ref().is_some_and(|v| v.len() > MAX_DATA_BYTES) {
                        return Err(Error::InvalidRequest("too much data".to_owned()));
                    }
                    let value = value.map(ExtValue::parse).transpose();
                    reply.data = Some(value.map_err(invalid)?);
                }
                api::Request::ReadRows(range) => reply.reads.push(range.try_into()?),
                api::Request::StartJob(job) => {
                    job.row.map(|row| reply.seen.check(row)).transpose()?;
                    let job = self.job(job, &reply.seen)?;
                    reply.jobs.push(job);
                }
                api::Request::ExportPart(part) => {
                    if !part.head.is_empty() && last_step != Some(true) {
                        let reason = "a head before the last part".to_owned();
                        return Err(Error::InvalidRequest(reason));
                    }
                    let pieces = part.pieces.into_iter().map(|piece| to_piece(piece, voices));
                    reply.part = Some(ExportPart {
                        pieces: pieces.collect::<Result<_>>()?,
                        state: part.state,
                        head: part.head,
                    });
                }
                api::Request::WriteNotes(api::RowNotes {
                    row,
                    category,
                    notes,
                }) => {
                    noted += notes.len();
                    let row = reply.seen.row(row)?;
                    reply
                        .notes
                        .push(RowNotes::new(row, category.try_into()?, notes)?);
                }
                api::Request::Skip(skipped) => reply.skipped.push(Skipped::new(skipped)?),
            }
        }
        if reply.part.is_some() != last_step.is_some() || last_step.is_some() && count != 1 {
            let reason = "an export takes one part and nothing else".to_owned();
            return Err(Error::InvalidRequest(reason));
        }
        let is_question = match reply.jobs.as_slice() {
            [] => true,
            [job] => job.row.is_none() && matches!(job.task, Task::Http(_) | Task::Cloud(_)),
            _ => false,
        };
        if is_check && !(is_question && count == reply.jobs.len() + reply.skipped.len()) {
            let reason = "a check takes one job that asks a server".to_owned();
            return Err(Error::InvalidRequest(reason));
        }
        if is_checked && count != reply.notes.len() + reply.skipped.len() + row_exts {
            let reason = "a check takes only notes and the ext of its rows at its end".to_owned();
            return Err(Error::InvalidRequest(reason));
        }
        if !is_check && !is_checked && !reply.skipped.is_empty() {
            let reason = "only a check has lines to skip".to_owned();
            return Err(Error::InvalidRequest(reason));
        }
        let rows = reply
            .reads
            .iter()
            .map(|range| range.before + range.after + 1);
        for (count, max, what) in [
            (reply.edits.len(), MAX_WRITES, "writes"),
            (new_rows, MAX_NEW_ROWS, "new rows"),
            (rows.sum(), MAX_ROWS, "rows"),
            (reply.jobs.len(), MAX_JOBS, "jobs"),
            (reply.notes.len().max(noted), MAX_NOTES, "notes"),
        ] {
            if count > max {
                return Err(Error::InvalidRequest(format!("too many {what}")));
            }
        }
        Ok(reply)
    }

    fn require(&self, capability: &Capability) -> Result<()> {
        if !self.manifest.capabilities.contains(capability) {
            let reason = format!("{capability} is not declared");
            return Err(Error::InvalidRequest(reason));
        }
        if !self.grant.approved.contains(capability) {
            return Err(Error::Unapproved(capability.to_string()));
        }
        Ok(())
    }

    fn export(&self, row: Option<u64>, call: api::ExportCall) -> Result<Task> {
        let api::ExportCall { file, options } = call;
        if !self.manifest.surfaces.contains(&Surface::ExportTarget) {
            let reason = "an export needs the surface export-target".to_owned();
            return Err(Error::InvalidRequest(reason));
        }
        if row.is_some() || !is_portable_name(&file) {
            return Err(Error::InvalidRequest(format!("export of {file:?}")));
        }
        // Otherwise the file would lack the voices without a word.
        if self.manifest.capabilities.contains(&Capability::ReadVoices) {
            self.require(&Capability::ReadVoices)?;
        }
        let project = self.folders.project.clone();
        Ok(Task::Export(Export::new(file, options, project)))
    }

    /// A request that does not fit the declaration is a flaw of the plugin, so it is found even without approval.
    fn job(&self, api::Job { id, row, task }: api::Job, seen: &Seen) -> Result<Job> {
        let (capability, task) = match task {
            api::Task::RunCommand(call) => {
                let is_named = |command: &Command| command.name == call.command;
                let (capability, command) =
                    self.declared(&call.command, Capability::command, is_named)?;
                let place = self.place(command.folder);
                let chosen = self.grant.programs.get(&command.program);
                let chosen = chosen.map(|program| program.path().to_owned());
                let work = self.folders.work.clone();
                let programs = self.programs.clone();
                let call = CommandCall::new(command, chosen, call.values, place, work, programs)?;
                (Some(capability), Task::Command(call))
            }
            api::Task::SendHttp(call) => {
                let is_named = |endpoint: &Endpoint| endpoint.name == call.endpoint;
                let (capability, endpoint) =
                    self.declared(&call.endpoint, Capability::endpoint, is_named)?;
                let chosen = self.grant.origins.get(&endpoint.name);
                let origin = chosen.unwrap_or(&endpoint.origin);
                let place = self.place(Folder::Artifacts);
                let login = self.grant.login(&endpoint.name, origin);
                let call = HttpCall::new(call, endpoint, origin, login, place)?;
                (Some(capability), Task::Http(call))
            }
            api::Task::Export(call) => (None, self.export(row, call)?),
            api::Task::SendCloud(call) => {
                let mut declared = self.manifest.capabilities.iter();
                let capability = declared
                    .find(|it| it.cloud().is_some_and(|paths| paths.contains(&call.path)))
                    .ok_or_else(|| {
                        Error::InvalidRequest(format!("{:?} is not declared", call.path))
                    })?;
                let body = ExtValue::parse(call.body).map_err(invalid)?;
                let path = call.path;
                (Some(capability), Task::Cloud(CloudCall { path, body }))
            }
            api::Task::Check(api::CheckCall {
                title,
                options,
                rows,
                max_rows,
            }) => {
                if row.is_some() {
                    return Err(Error::InvalidRequest("a check has no row".to_owned()));
                }
                let rows = rows.into_iter().map(|row| seen.check(row));
                let check = Check::new(
                    title.try_into()?,
                    options,
                    rows.collect::<Result<_>>()?,
                    max_rows,
                )?;
                (None, Task::Check(check))
            }
        };
        capability.map_or(Ok(()), |capability| self.require(capability))?;
        Ok(Job {
            id,
            row: row.map(RowId),
            task,
        })
    }

    fn declared<T>(
        &self,
        name: &str,
        declaration: fn(&Capability) -> Option<&T>,
        is_named: impl Fn(&T) -> bool,
    ) -> Result<(&Capability, &T)> {
        let mut declared = self
            .manifest
            .capabilities
            .iter()
            .filter_map(|capability| Some((capability, declaration(capability)?)));
        let found = declared.find(|(_, declaration)| is_named(declaration));
        found.ok_or_else(|| Error::InvalidRequest(format!("{name:?} is not declared")))
    }
}

fn invalid(error: impl ToString) -> Error {
    Error::InvalidRequest(error.to_string())
}

fn write(id: RowId, ns: Namespace, value: Option<String>) -> Result<Edit> {
    Ok(Edit::Field(match value {
        Some(value) => FieldEdit::SetExt {
            id,
            ns,
            value: ExtValue::parse(value).map_err(invalid)?,
        },
        None => FieldEdit::UnsetExt { id, ns },
    }))
}

fn to_time(api::Time { start_ms, end_ms }: api::Time) -> Result<Time> {
    Time::new(start_ms, end_ms).map_err(invalid)
}

fn to_piece(piece: api::Piece, voices: &[(RowId, Voice)]) -> Result<Piece> {
    Ok(match piece {
        api::Piece::Text(text) => Piece::Text(text),
        api::Piece::Zeros(count) => Piece::Zeros(count),
        api::Piece::Voice(api::VoiceSlice {
            row,
            offset,
            length,
            convert,
        }) => {
            let voice = voices.iter().find_map(|(id, voice)| match voice {
                Voice::Ready(file) if id.0 == row => Some(file),
                _ => None,
            });
            let is_inside = |size| offset.checked_add(length).is_some_and(|end| end <= size);
            let Some(file) = voice.filter(|file| is_inside(file.size)) else {
                return Err(Error::InvalidRequest(format!("voice of row {row}")));
            };
            let fitting = |it| Conversion::new(it).filter(|it| it.length(length).is_some());
            let convert = convert.map(|it| fitting(it).ok_or_else(|| invalid("conversion")));
            Piece::File {
                path: file.path.clone(),
                offset,
                length,
                convert: convert.transpose()?,
            }
        }
    })
}

impl RowRange {
    fn ids(self, rows: &Rows) -> Vec<RowId> {
        let before = std::iter::successors(rows.previous(self.around), |id| rows.previous(*id));
        let mut ids: Vec<_> = before.take(self.before).collect();
        ids.reverse();
        let from = rows.iter_from(Some(self.around)).map(|row| row.id);
        ids.extend(from.take(self.after + 1));
        ids
    }
}

impl TryFrom<api::RowRange> for RowRange {
    type Error = Error;

    fn try_from(range: api::RowRange) -> Result<Self> {
        let (before, after) = (range.before as usize, range.after as usize);
        if before.saturating_add(after) >= MAX_ROWS {
            return Err(Error::InvalidRequest("too many rows".to_owned()));
        }
        Ok(Self {
            around: RowId(range.around),
            before,
            after,
        })
    }
}

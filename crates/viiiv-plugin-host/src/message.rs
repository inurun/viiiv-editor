use serde::Deserialize;
use viiiv_core::{ExtValue, FieldEdit, Kind, Namespace, RowId, Rows, Script};

use crate::bindings::exports::viiiv::plugin::api;
use crate::command::CommandCall;
use crate::error::{Error, Result};
use crate::folder::{Folders, Place};
use crate::http::{Endpoint, HttpCall};
use crate::job::{Job, Task};
use crate::manifest::{Capability, Command, Folder, Manifest};
use crate::settings::Grant;

const MAX_WRITES: usize = 1_000;
const MAX_ROWS: usize = 1_000;
const MAX_JOBS: usize = 16;
const MAX_INPUT_BYTES: usize = 4 << 20;
pub(crate) const MAX_DATA_BYTES: usize = 1 << 20;

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum SlotValue {
    Unset,
    Number(f64),
    Numbers(Vec<f64>),
    Text(String),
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
        row: RowId,
        action: String,
    },
    SlotChanged {
        row: RowId,
        slot: String,
        value: SlotValue,
    },
    /// Answers `Reply::reads`.
    Rows(RowRange),
    /// Answers `Reply::jobs` with the result of `Job::run`. Send it only while the row is as it was when the job started.
    JobFinished {
        id: String,
        row: Option<RowId>,
        output: std::result::Result<String, String>,
    },
}

/// No value removes the ext.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Write {
    pub id: RowId,
    pub ns: Namespace,
    pub value: Option<ExtValue>,
}

impl From<Write> for FieldEdit {
    fn from(Write { id, ns, value }: Write) -> Self {
        match value {
            Some(value) => Self::SetExt { id, ns, value },
            None => Self::UnsetExt { id, ns },
        }
    }
}

/// What a plugin was given. An answer to it must not touch a script that has moved on.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Seen(Vec<api::Row>);

impl Seen {
    fn of(event: api::Event) -> Self {
        Self(match event {
            api::Event::Action(event) => vec![event.row],
            api::Event::SlotChanged(event) => vec![event.row],
            api::Event::Rows(rows) => rows,
            api::Event::JobFinished(event) => event.row.into_iter().collect(),
        })
    }

    fn contains(&self, id: u64) -> bool {
        self.0.iter().any(|row| row.id == id)
    }
}

#[derive(Debug, Default)]
pub struct Reply {
    /// Check with `Plugin::is_current` before performing anything.
    pub seen: Seen,
    pub writes: Vec<Write>,
    /// The new plugin data, if it changes.
    pub data: Option<Option<ExtValue>>,
    pub reads: Vec<RowRange>,
    pub jobs: Vec<Job>,
}

/// What one loaded plugin may see and do.
pub(crate) struct Access {
    pub(crate) manifest: Manifest,
    pub(crate) grant: Grant,
    pub(crate) folders: Folders,
}

impl Access {
    pub(crate) fn place(&self, folder: Folder) -> Place {
        let scope = self.grant.scope(&self.manifest);
        self.folders
            .place(folder, &self.manifest.id, scope.as_deref())
    }

    pub(crate) fn row(&self, script: &Script, id: RowId) -> Result<api::Row> {
        let mut budget = MAX_INPUT_BYTES;
        self.row_within(&mut budget, script, id)
    }

    fn row_within(&self, budget: &mut usize, script: &Script, id: RowId) -> Result<api::Row> {
        let mut spend = |bytes| {
            *budget = budget.checked_sub(bytes).ok_or(Error::InputTooLarge)?;
            Ok::<_, Error>(())
        };
        let missing = viiiv_core::Error::MissingRow(id);
        let row = script.rows().get(id).ok_or(missing)?;
        spend(row.text.len())?;
        let granted = self
            .grant
            .approved
            .iter()
            .filter_map(|capability| match capability {
                Capability::ReadExt(ns) if *ns != self.manifest.namespace => Some(ns),
                Capability::ReadExt(_) | Capability::RunCommand(_) | Capability::ConnectHttp(_) => {
                    None
                }
            });
        let mut ext = Vec::new();
        for ns in std::iter::once(&self.manifest.namespace).chain(granted) {
            if let Some(found) = script.ext(id, ns)? {
                spend(found.value.as_json().len())?;
                ext.push(api::Ext {
                    namespace: ns.as_str().to_owned(),
                    auto: found.auto,
                    value: found.value.as_json().to_owned(),
                });
            }
        }
        Ok(api::Row {
            id: id.0,
            kind: match row.kind {
                Kind::Line => api::RowKind::Line,
                Kind::Section => api::RowKind::Section,
            },
            text: row.text.to_string(),
            ext,
        })
    }

    pub(crate) fn event(&self, script: &Script, event: Event) -> Result<api::Event> {
        Ok(match event {
            Event::Action { row, action } => api::Event::Action(api::Action {
                row: self.row(script, row)?,
                action,
            }),
            Event::SlotChanged { row, slot, value } => api::Event::SlotChanged(api::SlotChange {
                row: self.row(script, row)?,
                slot,
                value: match value {
                    SlotValue::Unset => api::SlotValue::Unset,
                    SlotValue::Number(number) => api::SlotValue::Number(number),
                    SlotValue::Numbers(numbers) => api::SlotValue::Numbers(numbers),
                    SlotValue::Text(text) => api::SlotValue::Text(text),
                },
            }),
            Event::Rows(range) => {
                let mut budget = MAX_INPUT_BYTES;
                let rows = range.ids(script.rows()).into_iter();
                let rows = rows.map(|id| self.row_within(&mut budget, script, id));
                api::Event::Rows(rows.collect::<Result<_>>()?)
            }
            Event::JobFinished { id, row, output } => {
                let row = row.map(|row| self.row(script, row)).transpose()?;
                api::Event::JobFinished(api::JobResult { id, row, output })
            }
        })
    }

    pub(crate) fn see(&self, script: &Script, row: Option<RowId>) -> Result<Seen> {
        let row = row.map(|row| self.row(script, row)).transpose()?;
        Ok(Seen(row.into_iter().collect()))
    }

    pub(crate) fn is_current(&self, script: &Script, seen: &Seen) -> bool {
        let mut budget = MAX_INPUT_BYTES;
        seen.0.iter().all(|row| {
            let current = self.row_within(&mut budget, script, RowId(row.id));
            current.is_ok_and(|current| current == *row)
        })
    }

    pub(crate) fn reply(&self, event: api::Event, requests: Vec<api::Request>) -> Result<Reply> {
        let mut reply = Reply {
            seen: Seen::of(event),
            ..Reply::default()
        };
        let not_given =
            |row| Error::InvalidRequest(format!("row {row} did not come with the event"));
        for request in requests {
            match request {
                api::Request::WriteExt(api::ExtWrite { row, value }) => {
                    if !reply.seen.contains(row) {
                        return Err(not_given(row));
                    }
                    let value = value.map(ExtValue::parse).transpose();
                    reply.writes.push(Write {
                        id: RowId(row),
                        ns: self.manifest.namespace.clone(),
                        value: value.map_err(|error| Error::InvalidRequest(error.to_string()))?,
                    });
                }
                api::Request::WriteData(value) => {
                    if value.as_ref().is_some_and(|v| v.len() > MAX_DATA_BYTES) {
                        return Err(Error::InvalidRequest("too much data".to_owned()));
                    }
                    let value = value.map(ExtValue::parse).transpose();
                    reply.data =
                        Some(value.map_err(|error| Error::InvalidRequest(error.to_string()))?);
                }
                api::Request::ReadRows(range) => reply.reads.push(range.try_into()?),
                api::Request::StartJob(job) => {
                    if let Some(row) = job.row.filter(|row| !reply.seen.contains(*row)) {
                        return Err(not_given(row));
                    }
                    reply.jobs.push(self.job(job)?);
                }
            }
        }
        let rows = reply
            .reads
            .iter()
            .map(|range| range.before + range.after + 1);
        for (count, max, what) in [
            (reply.writes.len(), MAX_WRITES, "writes"),
            (rows.sum(), MAX_ROWS, "rows"),
            (reply.jobs.len(), MAX_JOBS, "jobs"),
        ] {
            if count > max {
                return Err(Error::InvalidRequest(format!("too many {what}")));
            }
        }
        Ok(reply)
    }

    /// A request that does not fit the declaration is a flaw of the plugin, so it is found even without approval.
    fn job(&self, api::Job { id, row, task }: api::Job) -> Result<Job> {
        let (capability, task) = match task {
            api::Task::RunCommand(call) => {
                let is_named = |command: &Command| command.name == call.command;
                let (capability, command) =
                    self.declared(&call.command, Capability::command, is_named)?;
                let place = self.place(command.folder);
                let call =
                    CommandCall::new(command, call.values, place, self.folders.work.clone())?;
                (capability, Task::Command(call))
            }
            api::Task::SendHttp(call) => {
                let is_named = |endpoint: &Endpoint| endpoint.name == call.endpoint;
                let (capability, endpoint) =
                    self.declared(&call.endpoint, Capability::endpoint, is_named)?;
                let chosen = self.grant.origins.get(&endpoint.name);
                let origin = chosen.unwrap_or(&endpoint.origin);
                let place = self.place(Folder::Artifacts);
                let call = HttpCall::new(call, endpoint, origin, place)?;
                (capability, Task::Http(call))
            }
        };
        if !self.grant.approved.contains(capability) {
            return Err(Error::Unapproved(capability.to_string()));
        }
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

use std::collections::BTreeSet;

use viiiv_core::{ExtValue, FieldEdit, Kind, Namespace, RowId, Rows, Script};

use crate::bindings::exports::viiiv::plugin::api;
use crate::error::{Error, Result};
use crate::job::{Folders, Job};
use crate::manifest::{Capability, Manifest};

const MAX_WRITES: usize = 1_000;
const MAX_ROWS: usize = 1_000;
const MAX_JOBS: usize = 16;
const MAX_INPUT_BYTES: usize = 4 << 20;

#[derive(Clone, Debug, PartialEq)]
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
    /// Answers `Reply::jobs` with the result of `Job::run`.
    JobFinished {
        id: String,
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

#[derive(Debug, Default)]
pub struct Reply {
    pub writes: Vec<Write>,
    pub reads: Vec<RowRange>,
    pub jobs: Vec<Job>,
}

/// What one loaded plugin may see and do.
pub(crate) struct Access {
    pub(crate) manifest: Manifest,
    pub(crate) approved: BTreeSet<Capability>,
    pub(crate) folders: Folders,
}

impl Access {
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
            .approved
            .iter()
            .filter_map(|capability| match capability {
                Capability::ReadExt(ns) if *ns != self.manifest.namespace => Some(ns),
                Capability::ReadExt(_) | Capability::RunCommand(_) => None,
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
            Event::JobFinished { id, output } => {
                api::Event::JobFinished(api::JobResult { id, output })
            }
        })
    }

    pub(crate) fn reply(&self, requests: Vec<api::Request>) -> Result<Reply> {
        let mut reply = Reply::default();
        for request in requests {
            match request {
                api::Request::WriteExt(api::ExtWrite { row, value }) => {
                    let value = value.map(ExtValue::parse).transpose();
                    reply.writes.push(Write {
                        id: RowId(row),
                        ns: self.manifest.namespace.clone(),
                        value: value.map_err(|error| Error::InvalidRequest(error.to_string()))?,
                    });
                }
                api::Request::ReadRows(range) => reply.reads.push(range.try_into()?),
                api::Request::StartJob(job) => reply.jobs.push(self.job(job)?),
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

    fn job(&self, job: api::Job) -> Result<Job> {
        let is_requested = |capability: &&Capability| {
            capability
                .command()
                .is_some_and(|command| command.name == job.command)
        };
        let mut declared = self.manifest.capabilities.iter();
        let Some(capability) = declared.find(is_requested) else {
            let reason = format!("command {:?} is not declared", job.command);
            return Err(Error::InvalidRequest(reason));
        };
        match capability.command() {
            Some(command) if self.approved.contains(capability) => Job::new(
                job.id,
                command,
                job.values,
                &self.folders,
                &self.manifest.id,
            ),
            _ => Err(Error::Unapproved(job.command)),
        }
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

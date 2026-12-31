use std::time::Duration;

use viiiv_core::{ExtValue, RowId};

use crate::command::CommandCall;
use crate::export::Export;
use crate::http::HttpCall;
use crate::note::Check;
use crate::text::Text;
use crate::texts;

/// An approved task that the Host runs outside the plugin.
#[derive(Debug)]
pub struct Job {
    pub(crate) id: String,
    pub(crate) row: Option<RowId>,
    pub(crate) task: Task,
}

#[derive(Debug)]
pub(crate) enum Task {
    Command(CommandCall),
    Http(HttpCall),
    Export(Export),
    Cloud(CloudCall),
    Check(Check),
}

/// A request to the viiiv Cloud, which only the Host can send because it has the token.
#[derive(Debug)]
pub struct CloudCall {
    pub path: String,
    pub body: ExtValue,
}

impl Job {
    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn row(&self) -> Option<RowId> {
        self.row
    }

    /// Nothing if `run` does the whole job.
    pub fn export(&self) -> Option<&Export> {
        match &self.task {
            Task::Export(export) => Some(export),
            Task::Command(_) | Task::Http(_) | Task::Cloud(_) | Task::Check(_) => None,
        }
    }

    /// Nothing if `run` does the whole job.
    pub fn cloud(&self) -> Option<&CloudCall> {
        match &self.task {
            Task::Cloud(call) => Some(call),
            Task::Command(_) | Task::Http(_) | Task::Export(_) | Task::Check(_) => None,
        }
    }

    /// Nothing if `run` does the whole job.
    pub fn check(&self) -> Option<&Check> {
        match &self.task {
            Task::Check(check) => Some(check),
            Task::Command(_) | Task::Http(_) | Task::Export(_) | Task::Cloud(_) => None,
        }
    }

    /// Blocks until the task ends or `limit` passes. A program that waits for its turn starts only if `is_wanted`.
    pub fn run(&self, limit: Duration, is_wanted: impl Fn() -> bool) -> Result<String, Text> {
        match &self.task {
            Task::Command(call) => call.run(limit, is_wanted),
            Task::Http(call) => call.run(limit),
            Task::Export(_) | Task::Cloud(_) | Task::Check(_) => Err(texts::needs_the_host()),
        }
    }
}

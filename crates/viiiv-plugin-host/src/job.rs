use std::time::Duration;

use viiiv_core::RowId;

use crate::command::CommandCall;
use crate::export::Export;
use crate::http::HttpCall;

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
            Task::Command(_) | Task::Http(_) => None,
        }
    }

    /// Blocks until the task ends or `limit` passes.
    pub fn run(&self, limit: Duration) -> Result<String, String> {
        match &self.task {
            Task::Command(call) => call.run(limit),
            Task::Http(call) => call.run(limit),
            Task::Export(_) => Err("an export needs the script".to_owned()),
        }
    }
}

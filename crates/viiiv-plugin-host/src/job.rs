use std::time::Duration;

use viiiv_core::RowId;

use crate::command::CommandCall;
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
}

impl Job {
    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn row(&self) -> Option<RowId> {
        self.row
    }

    /// Blocks until the task ends or `limit` passes.
    pub fn run(&self, limit: Duration) -> Result<String, String> {
        match &self.task {
            Task::Command(call) => call.run(limit),
            Task::Http(call) => call.run(limit),
        }
    }
}

use std::error::Error;
use std::path::Path;

use tracing::Level;
use tracing::subscriber::set_global_default;
use tracing_appender::rolling::{RollingFileAppender, Rotation};
use tracing_subscriber::filter::Targets;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::{Registry, fmt};

const MAX_FILES: usize = 7;
/// Libraries log addresses and headers, so only our own events are kept.
const OWN_TARGETS: &str = "viiiv";

/// Writes one JSON object per event to a file per day in `dir`.
pub(crate) fn start(dir: &Path) -> Result<(), Box<dyn Error>> {
    Ok(set_global_default(subscriber(dir)?)?)
}

fn subscriber(dir: &Path) -> Result<impl tracing::Subscriber + Send + Sync, Box<dyn Error>> {
    let files = RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix("viiiv")
        .filename_suffix("jsonl")
        .max_log_files(MAX_FILES)
        .build(dir)?;
    let targets = Targets::new().with_target(OWN_TARGETS, Level::INFO);
    let layer = fmt::layer().json().with_ansi(false).with_writer(files);
    Ok(Registry::default().with(targets).with(layer))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_our_own_events_reach_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let subscriber = subscriber(dir.path()).unwrap();
        tracing::subscriber::with_default(subscriber, || {
            tracing::info!(target: "viiiv_host::shelf", plugin = "a.b", "plugin loaded");
            tracing::debug!(target: "viiiv_host::shelf", "detail");
            tracing::error!(target: "reqwest", "https://user:password@example.com");
        });
        let mut files = std::fs::read_dir(dir.path()).unwrap();
        let log = std::fs::read_to_string(files.next().unwrap().unwrap().path()).unwrap();
        let lines: Vec<serde_json::Value> = log
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0]["fields"]["plugin"], "a.b");
    }
}

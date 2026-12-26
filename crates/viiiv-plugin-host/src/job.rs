use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use crate::error::{Error, Result};
use crate::manifest::{Argument, Command, Folder, PluginId};

const MAX_OUTPUT_BYTES: u64 = 4 << 20;
const EXIT_POLL: Duration = Duration::from_millis(10);

const ARTIFACTS: &str = "artifacts";
const WINDOWS_DEVICES: [&str; 6] = ["con", "prn", "aux", "nul", "conin$", "conout$"];

/// Both paths must be absolute. `plugin_data` belongs to one plugin and holds no Persisted data.
#[derive(Clone, Debug)]
pub struct Folders {
    pub project: PathBuf,
    pub plugin_data: PathBuf,
}

/// A command whose arguments fit the approved declaration.
#[derive(Debug)]
pub struct Job {
    id: String,
    program: String,
    args: Vec<Value>,
    root: PathBuf,
    /// Folders below `root` that lead to the only place the job may name.
    inner: Vec<String>,
}

#[derive(Debug)]
enum Value {
    Text(String),
    Path(String),
}

impl Job {
    pub(crate) fn new(
        id: String,
        command: &Command,
        values: Vec<String>,
        folders: &Folders,
        plugin: &PluginId,
    ) -> Result<Self> {
        let mut values = values.into_iter();
        let mut args = Vec::with_capacity(command.args.len());
        for argument in &command.args {
            args.push(match argument {
                Argument::Literal(literal) => Value::Text(literal.clone()),
                Argument::Choice(choices) => {
                    let value = values.next().filter(|value| choices.contains(value));
                    Value::Text(value.ok_or_else(|| mismatch(command))?)
                }
                Argument::Path => {
                    let value = values.next().filter(|value| is_inner_path(value));
                    Value::Path(value.ok_or_else(|| mismatch(command))?)
                }
            });
        }
        if values.next().is_some() {
            return Err(mismatch(command));
        }
        let (root, inner) = match command.folder {
            Folder::Artifacts => {
                let inner = vec![ARTIFACTS.to_owned(), plugin.as_str().to_owned()];
                (&folders.project, inner)
            }
            Folder::PluginData => (&folders.plugin_data, Vec::new()),
        };
        Ok(Self {
            id,
            program: command.program.clone(),
            args,
            root: root.clone(),
            inner,
        })
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    /// Blocks until the program exits or `limit` passes. Returns its standard output.
    pub fn run(&self, limit: Duration) -> std::result::Result<String, String> {
        let deadline = Instant::now() + limit;
        let mut child = self.spawn().map_err(|error| error.to_string())?;
        let result = finish(&mut child, deadline);
        if result.is_err() {
            let _ = child.kill();
            let _ = child.wait();
        }
        result
    }

    fn spawn(&self) -> io::Result<Child> {
        let folder = open_folder(&self.root, &self.inner)?;
        let mut command = std::process::Command::new(&self.program);
        for arg in &self.args {
            match arg {
                Value::Text(text) => command.arg(text),
                Value::Path(path) => command.arg(resolve(&folder, path)?),
            };
        }
        command
            .current_dir(&folder)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
    }
}

fn mismatch(command: &Command) -> Error {
    Error::InvalidRequest(format!("arguments of command {:?}", command.name))
}

fn is_inner_path(path: &str) -> bool {
    path.split('/').all(is_portable_name)
}

/// Whether every platform takes `name` as one ordinary file name.
pub(crate) fn is_portable_name(name: &str) -> bool {
    let is_forbidden = |c: char| c.is_control() || r#"<>:"/\|?*"#.contains(c);
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    let stem = stem.to_ascii_lowercase();
    let port = stem.strip_prefix("com").or(stem.strip_prefix("lpt"));
    let mut number = port.unwrap_or_default().chars();
    let is_port = matches!(
        (number.next(), number.next()),
        (Some('1'..='9' | '¹' | '²' | '³'), None)
    );
    !name.is_empty()
        && !name.contains(is_forbidden)
        && !name.ends_with(['.', ' '])
        && !is_port
        && !WINDOWS_DEVICES.contains(&&*stem)
}

/// Refuses links, because one could make Persisted data look like a folder of the plugin.
fn open_folder(root: &Path, inner: &[String]) -> io::Result<PathBuf> {
    let mut folder = root.to_owned();
    for name in inner {
        folder.push(name);
        match fs::create_dir(&folder) {
            Err(error) if error.kind() != io::ErrorKind::AlreadyExists => return Err(error),
            _ => {}
        }
        if !folder.symlink_metadata()?.is_dir() {
            let reason = format!("{} is not a folder", folder.display());
            return Err(io::Error::new(io::ErrorKind::NotADirectory, reason));
        }
    }
    Ok(folder)
}

/// Refuses links that lead out of the folder. The path itself may not exist yet.
fn resolve(folder: &Path, path: &str) -> io::Result<PathBuf> {
    let full = folder.join(path);
    for ancestor in full.ancestors() {
        match ancestor.symlink_metadata() {
            Ok(_) if ancestor.canonicalize()?.starts_with(folder.canonicalize()?) => {
                return Ok(full);
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Ok(_) => break,
            Err(error) => return Err(error),
        }
    }
    let reason = format!("{path:?} leads out of the folder");
    Err(io::Error::new(io::ErrorKind::PermissionDenied, reason))
}

fn finish(child: &mut Child, deadline: Instant) -> std::result::Result<String, String> {
    let timeout = || "timed out".to_owned();
    let remaining = || deadline.saturating_duration_since(Instant::now());
    let output = child.stdout.take().ok_or("no output")?;
    let (sender, receiver) = mpsc::channel();
    // A descendant can keep the pipe open after the program is killed, so the reader is not joined.
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let read = output.take(MAX_OUTPUT_BYTES + 1).read_to_end(&mut bytes);
        let _ = sender.send(read.map(|_| bytes));
    });
    let bytes = receiver
        .recv_timeout(remaining())
        .map_err(|_| timeout())?
        .map_err(|error| error.to_string())?;
    if bytes.len() as u64 > MAX_OUTPUT_BYTES {
        return Err("returned too much output".to_owned());
    }
    loop {
        match child.try_wait().map_err(|error| error.to_string())? {
            Some(status) if status.success() => {
                return String::from_utf8(bytes).map_err(|error| error.to_string());
            }
            Some(status) => return Err(status.to_string()),
            None if remaining().is_zero() => return Err(timeout()),
            None => std::thread::sleep(EXIT_POLL.min(remaining())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(args: Vec<Argument>, values: &[&str]) -> Result<Job> {
        let command = Command {
            name: "test".into(),
            program: "test".into(),
            args,
            folder: Folder::Artifacts,
        };
        let folders = Folders {
            project: "/project".into(),
            plugin_data: "/data".into(),
        };
        let values = values.iter().map(|value| (*value).to_owned()).collect();
        let plugin = PluginId::try_from("com.example.test".to_owned()).unwrap();
        Job::new("1".into(), &command, values, &folders, &plugin)
    }

    #[test]
    fn values_must_fit_the_declared_shape() {
        let shape = || {
            vec![
                Argument::Literal("-i".into()),
                Argument::Path,
                Argument::Choice(vec!["wav".into(), "mp3".into()]),
            ]
        };
        assert!(job(shape(), &["voice/1.wav", "mp3"]).is_ok());
        for values in [
            &["voice/1.wav"][..],
            &["voice/1.wav", "ogg"],
            &["voice/1.wav", "mp3", "extra"],
            &["mp3", "voice/1.wav"],
        ] {
            assert!(job(shape(), values).is_err(), "{values:?}");
        }
    }

    #[test]
    fn paths_stay_inside_the_folder() {
        for path in ["a/b.wav", "声/1 (2).wav", "console", "com", "com10", "lpt0"] {
            assert!(job(vec![Argument::Path], &[path]).is_ok(), "{path}");
        }
        for path in [
            "",
            "/",
            "/etc/passwd",
            "..",
            "../a",
            "a/../../b",
            "a//b",
            ".",
            "a/.",
            "C:/a",
            "a\\..\\b",
            "a:stream",
            ".. /a",
            "a\0",
        ] {
            assert!(job(vec![Argument::Path], &[path]).is_err(), "{path:?}");
        }
    }

    #[cfg(unix)]
    fn run(
        program: &str,
        args: Vec<Value>,
        folder: PathBuf,
    ) -> std::result::Result<String, String> {
        let job = Job {
            id: "1".into(),
            program: program.into(),
            args,
            root: folder,
            inner: Vec::new(),
        };
        job.run(Duration::from_millis(300))
    }

    #[cfg(unix)]
    #[test]
    fn arguments_never_reach_a_shell() {
        let args = vec![Value::Text("$HOME `id`; *".into())];
        let output = run("echo", args, std::env::temp_dir());
        assert_eq!(output.unwrap(), "$HOME `id`; *\n");
    }

    #[cfg(unix)]
    #[test]
    fn a_job_that_hangs_floods_or_fails_is_an_error() {
        let args = |arg: &str| vec![Value::Text(arg.into())];
        let start = Instant::now();
        assert!(run("sleep", args("60"), std::env::temp_dir()).is_err());
        assert!(run("yes", args("y"), std::env::temp_dir()).is_err());
        assert!(run("false", Vec::new(), std::env::temp_dir()).is_err());
        assert!(start.elapsed() < Duration::from_secs(10));
    }

    #[cfg(unix)]
    #[test]
    fn links_do_not_lead_out_of_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let (inside, outside) = (dir.path().join("inside"), dir.path().join("outside"));
        for folder in [&inside, &outside] {
            fs::create_dir(folder).unwrap();
        }
        std::os::unix::fs::symlink(&outside, inside.join("link")).unwrap();
        std::os::unix::fs::symlink("missing", inside.join("dangling")).unwrap();
        assert!(resolve(&inside, "new/voice.wav").is_ok());
        for path in ["link", "link/voice.wav", "dangling"] {
            assert!(resolve(&inside, path).is_err(), "{path}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn persisted_data_cannot_pose_as_artifacts() {
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("scripts");
        fs::create_dir(&script).unwrap();
        let artifacts = dir.path().join(ARTIFACTS);
        let inner = [ARTIFACTS.to_owned(), "plugin".to_owned()];
        std::os::unix::fs::symlink(&script, &artifacts).unwrap();
        assert!(open_folder(dir.path(), &inner).is_err());
        assert_eq!(fs::read_dir(&script).unwrap().count(), 0);

        fs::remove_file(&artifacts).unwrap();
        let folder = open_folder(dir.path(), &inner).unwrap();
        assert_eq!(folder, artifacts.join("plugin"));
        fs::remove_dir(&folder).unwrap();
        std::os::unix::fs::symlink(&script, &folder).unwrap();
        assert!(open_folder(dir.path(), &inner).is_err());
    }
}

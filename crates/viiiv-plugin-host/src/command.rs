use std::fs;
use std::io::{self, Read};
use std::path::PathBuf;
use std::process::{Child, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use tempfile::TempDir;

use crate::error::{Error, Result};
use crate::folder::{Place, is_inner_path, resolve};
use crate::manifest::{Argument, Command};

const MAX_OUTPUT_BYTES: u64 = 4 << 20;
const EXIT_POLL: Duration = Duration::from_millis(10);
/// The environment of the Host may hold secrets, so a program gets only what it needs to start.
const ENVIRONMENT: &[&str] = if cfg!(windows) {
    &[
        "PATH",
        "PATHEXT",
        "SYSTEMDRIVE",
        "SYSTEMROOT",
        "TEMP",
        "TMP",
        "USERPROFILE",
        "WINDIR",
    ]
} else {
    &["HOME", "LANG", "LC_ALL", "LC_CTYPE", "PATH", "TMPDIR"]
};

/// A command whose arguments fit the approved declaration.
#[derive(Debug)]
pub(crate) struct CommandCall {
    program: String,
    args: Vec<Value>,
    place: Place,
    work: PathBuf,
}

#[derive(Debug)]
enum Value {
    Text(String),
    Path(String),
}

impl CommandCall {
    pub(crate) fn new(
        command: &Command,
        values: Vec<String>,
        place: Place,
        work: PathBuf,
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
        Ok(Self {
            program: command.program.clone(),
            args,
            place,
            work,
        })
    }

    /// Blocks until the program exits or `limit` passes. Returns its standard output.
    pub(crate) fn run(&self, limit: Duration) -> std::result::Result<String, String> {
        let deadline = Instant::now() + limit;
        let start = || {
            let folder = self.start_folder()?;
            let child = self.spawn(&folder)?;
            Ok((folder, child))
        };
        let (_folder, mut child) = start().map_err(|error: io::Error| error.to_string())?;
        let result = finish(&mut child, deadline);
        if result.is_err() {
            let _ = child.kill();
            let _ = child.wait();
        }
        result
    }

    /// Many programs load settings or code from where they start, so nobody can have put anything there.
    fn start_folder(&self) -> io::Result<TempDir> {
        fs::create_dir_all(&self.work)?;
        tempfile::tempdir_in(&self.work)
    }

    fn spawn(&self, start: &TempDir) -> io::Result<Child> {
        let folder = self.place.create()?;
        let mut command = std::process::Command::new(&self.program);
        for arg in &self.args {
            match arg {
                Value::Text(text) => command.arg(text),
                Value::Path(path) => command.arg(resolve(&folder, path)?),
            };
        }
        let environment = ENVIRONMENT
            .iter()
            .filter_map(|name| Some((name, std::env::var_os(name)?)));
        command
            .env_clear()
            .envs(environment)
            .current_dir(start)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
    }
}

fn mismatch(command: &Command) -> Error {
    Error::InvalidRequest(format!("arguments of command {:?}", command.name))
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
    use crate::manifest::Folder;

    fn call(args: Vec<Argument>, values: &[&str]) -> Result<CommandCall> {
        let command = Command {
            name: "test".into(),
            program: "test".into(),
            args,
            folder: Folder::Artifacts,
        };
        let values = values.iter().map(|value| (*value).to_owned()).collect();
        let place = Place::new("/data".into(), Vec::new());
        CommandCall::new(&command, values, place, "/work".into())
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
        assert!(call(shape(), &["voice/1.wav", "mp3"]).is_ok());
        for values in [
            &["voice/1.wav"][..],
            &["voice/1.wav", "ogg"],
            &["voice/1.wav", "mp3", "extra"],
            &["mp3", "voice/1.wav"],
        ] {
            assert!(call(shape(), values).is_err(), "{values:?}");
        }
    }

    #[cfg(unix)]
    fn run(
        program: &str,
        args: Vec<Value>,
        folder: PathBuf,
    ) -> std::result::Result<String, String> {
        let work = tempfile::tempdir().unwrap();
        let call = CommandCall {
            program: program.into(),
            args,
            place: Place::new(folder, Vec::new()),
            work: work.path().join("work"),
        };
        let result = call.run(Duration::from_millis(300));
        assert_eq!(fs::read_dir(&call.work).unwrap().count(), 0);
        result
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
    fn a_program_starts_in_an_empty_folder_and_gets_the_full_path_of_a_file() {
        let folder = tempfile::tempdir().unwrap();
        fs::write(folder.path().join("a.txt"), "content").unwrap();
        let run = |program, args| run(program, args, folder.path().to_owned());
        assert_eq!(run("ls", vec![Value::Text("-A".into())]).unwrap(), "");
        let path = || vec![Value::Path("a.txt".into())];
        assert_eq!(run("cat", path()).unwrap(), "content");
        let full = folder.path().join("a.txt");
        assert_eq!(
            run("echo", path()).unwrap().trim_end(),
            full.to_str().unwrap()
        );
        assert!(run("cat", vec![Value::Text("a.txt".into())]).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_program_that_hangs_floods_or_fails_is_an_error() {
        let args = |arg: &str| vec![Value::Text(arg.into())];
        let start = Instant::now();
        assert!(run("sleep", args("60"), std::env::temp_dir()).is_err());
        assert!(run("yes", args("y"), std::env::temp_dir()).is_err());
        assert!(run("false", Vec::new(), std::env::temp_dir()).is_err());
        assert!(start.elapsed() < Duration::from_secs(10));
    }

    #[cfg(unix)]
    #[test]
    fn a_program_sees_only_the_allowed_environment() {
        // Cargo sets CARGO_MANIFEST_DIR for this process.
        assert!(std::env::var_os("CARGO_MANIFEST_DIR").is_some());
        let output = run("env", Vec::new(), std::env::temp_dir()).unwrap();
        let names = output.lines().filter_map(|line| line.split_once('='));
        let names: Vec<_> = names.map(|(name, _)| name).collect();
        assert!(names.contains(&"PATH"));
        assert!(names.iter().all(|name| ENVIRONMENT.contains(name)));
    }
}

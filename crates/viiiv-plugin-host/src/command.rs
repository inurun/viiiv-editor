use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime};

use tempfile::TempDir;

use crate::error::{Error, Result};
use crate::folder::{MAX_SAVED_BYTES, Place, is_inner_path, resolve};
use crate::manifest::{Argument, Command};
use crate::text::Text;
use crate::texts;

const MAX_OUTPUT_BYTES: u64 = 4 << 20;
const MAX_TEXT_BYTES: usize = 8 << 10;
const EXIT_POLL: Duration = Duration::from_millis(10);
const OUTPUT_POLL: Duration = Duration::from_millis(100);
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
    command: Command,
    /// What a person chose instead of the declared program.
    chosen: Option<PathBuf>,
    args: Vec<Value>,
    place: Place,
    work: PathBuf,
    programs: Arc<Programs>,
}

#[derive(Debug)]
enum Value {
    Text(String),
    Path(String),
    /// Where the file goes once the program has made it.
    Output(String),
}

/// Why a run has failed.
enum Stop {
    /// Trying again would not help.
    Final(Text),
    Failed(Text),
}

impl From<io::Error> for Stop {
    fn from(error: io::Error) -> Self {
        Self::Final(error.into())
    }
}

/// When the last run ended. It is held while the program runs.
type Turn = Arc<Mutex<Option<Instant>>>;

/// The programs that the plugins of a Host run.
#[derive(Debug, Default)]
pub(crate) struct Programs {
    /// One for each program that runs only once at a time.
    turns: Mutex<BTreeMap<String, Turn>>,
    running: Mutex<Running>,
}

#[derive(Debug, Default)]
struct Running {
    is_over: bool,
    children: Vec<Arc<Mutex<Child>>>,
}

impl Programs {
    fn turn_of(&self, program: &str) -> Turn {
        let mut turns = lock(&self.turns);
        turns.entry(program.to_owned()).or_default().clone()
    }

    fn is_over(&self) -> bool {
        lock(&self.running).is_over
    }

    /// Ends all programs and starts no other. One that hangs would stay after the Host and block the next run.
    pub(crate) fn stop(&self) {
        let mut running = lock(&self.running);
        running.is_over = true;
        for child in running.children.drain(..) {
            end(&mut lock(&child));
        }
    }

    fn start(&self, command: &mut std::process::Command) -> io::Result<Arc<Mutex<Child>>> {
        let mut running = lock(&self.running);
        if running.is_over {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let child = Arc::new(Mutex::new(command.spawn()?));
        running.children.push(child.clone());
        Ok(child)
    }

    fn forget(&self, child: &Arc<Mutex<Child>>) {
        let mut running = lock(&self.running);
        running.children.retain(|other| !Arc::ptr_eq(other, child));
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn end(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

/// Tells when a program does nothing more to the file that it has made.
struct Watch {
    file: PathBuf,
    idle: Duration,
    seen: Option<(u64, SystemTime)>,
    since: Instant,
}

impl Watch {
    fn is_idle(&mut self) -> bool {
        let made = self.file.metadata().ok().filter(|made| made.len() > 0);
        let seen = made.and_then(|made| Some((made.len(), made.modified().ok()?)));
        if seen.is_none() || seen != self.seen {
            self.seen = seen;
            self.since = Instant::now();
        }
        self.since.elapsed() >= self.idle
    }
}

impl CommandCall {
    pub(crate) fn new(
        command: &Command,
        chosen: Option<PathBuf>,
        values: Vec<String>,
        place: Place,
        work: PathBuf,
        programs: Arc<Programs>,
    ) -> Result<Self> {
        let mut values = values.into_iter();
        let mut args = Vec::with_capacity(command.args.len());
        for argument in &command.args {
            let mut value = |is_valid: &dyn Fn(&String) -> bool| {
                let value = values.next().filter(|value| is_valid(value));
                value.ok_or_else(|| mismatch(command))
            };
            args.push(match argument {
                Argument::Literal(literal) => Value::Text(literal.clone()),
                Argument::Choice(choices) => Value::Text(value(&|it| choices.contains(it))?),
                Argument::Path => Value::Path(value(&|it| is_inner_path(it))?),
                Argument::Output => Value::Output(value(&|it| is_inner_path(it))?),
                Argument::Text(start) => match value(&|it| is_plain(it))? {
                    value if value.is_empty() => continue,
                    value => Value::Text(format!("{start}{value}")),
                },
            });
        }
        if values.next().is_some() {
            return Err(mismatch(command));
        }
        Ok(Self {
            command: command.clone(),
            chosen,
            args,
            place,
            work,
            programs,
        })
    }

    /// Blocks until the program exits or `limit` passes, without the time that others take before it.
    /// Returns its standard output, or nothing if it makes a file.
    /// `is_wanted` is asked before each start, since much can change while others take their turns.
    pub(crate) fn run(
        &self,
        limit: Duration,
        is_wanted: impl Fn() -> bool,
    ) -> std::result::Result<String, Text> {
        let Some(turns) = self.command.turns else {
            return self.run_once(limit).map_err(Stop::reason);
        };
        let pause = Duration::from_millis(turns.pause_ms.into());
        let limit_once = Duration::from_millis(turns.limit_ms.into());
        let turn = self.programs.turn_of(&self.command.program);
        let mut last = lock(&turn);
        let deadline = Instant::now() + limit;
        let mut attempt = 1;
        loop {
            // Another job may have made the file meanwhile.
            if self.is_done()? {
                return Ok(String::new());
            }
            if let Some(last) = *last {
                sleep((last + pause).saturating_duration_since(Instant::now()));
            }
            if self.programs.is_over() || !is_wanted() {
                return Err(texts::not_wanted());
            }
            let left = deadline.saturating_duration_since(Instant::now());
            let result = self.run_once(limit_once.min(left));
            *last = Some(Instant::now());
            match result {
                Err(Stop::Failed(_))
                    if attempt < turns.attempts && Instant::now() + pause < deadline =>
                {
                    attempt += 1;
                }
                result => return result.map_err(Stop::reason),
            }
        }
    }

    fn output(&self) -> Option<&str> {
        self.args.iter().find_map(|arg| match arg {
            Value::Output(path) => Some(&**path),
            Value::Text(_) | Value::Path(_) => None,
        })
    }

    fn is_done(&self) -> io::Result<bool> {
        let made = self
            .output()
            .map(|path| self.place.find(path))
            .transpose()?;
        Ok(made.flatten().is_some())
    }

    fn run_once(&self, limit: Duration) -> std::result::Result<String, Stop> {
        if self.is_done()? {
            return Ok(String::new());
        }
        let deadline = Instant::now() + limit;
        let folder = self.start_folder()?;
        let watch = self.command.turns.zip(self.output());
        let mut watch = watch.map(|(turns, path)| Watch {
            file: folder.path().join(file_name(path)),
            idle: Duration::from_millis(turns.idle_ms.into()),
            seen: None,
            since: Instant::now(),
        });
        let child = self.spawn(folder.path())?;
        let result = finish(&child, || {
            Instant::now() >= deadline || watch.as_mut().is_some_and(Watch::is_idle)
        });
        if result.is_err() {
            end(&mut lock(&child));
        }
        self.programs.forget(&child);
        let printed = result.map_err(Stop::Failed)?;
        let Some(path) = self.output() else {
            return Ok(printed);
        };
        let made = read_made(&folder.path().join(file_name(path)))?;
        let made = made.ok_or_else(|| Stop::Failed(texts::no_file_made()))?;
        self.place.write(path, &made)?;
        Ok(String::new())
    }

    /// Many programs load settings or code from where they start, so nobody can have put anything there.
    fn start_folder(&self) -> io::Result<TempDir> {
        fs::create_dir_all(&self.work)?;
        tempfile::tempdir_in(&self.work)
    }

    fn program(&self) -> &Path {
        let chosen = self.chosen.as_deref();
        let found = chosen.or_else(|| self.command.usual_place());
        found.unwrap_or(Path::new(&self.command.program))
    }

    fn spawn(&self, start: &Path) -> std::result::Result<Arc<Mutex<Child>>, Stop> {
        let folder = self.place.create()?;
        let mut command = std::process::Command::new(self.program());
        for arg in &self.args {
            match arg {
                Value::Text(text) => command.arg(text),
                Value::Path(path) => command.arg(resolve(&folder, path)?),
                Value::Output(path) => command.arg(start.join(file_name(path))),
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
            .stderr(Stdio::null());
        let child = self.programs.start(&mut command);
        child.map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => Stop::Final(texts::no_program(&self.command.program)),
            _ => error.into(),
        })
    }
}

impl Stop {
    fn reason(self) -> Text {
        match self {
            Self::Final(reason) | Self::Failed(reason) => reason,
        }
    }
}

fn is_plain(value: &str) -> bool {
    value.len() <= MAX_TEXT_BYTES && !value.contains(char::is_control)
}

/// The program may go by the extension.
fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// What the program has made, unless it is empty or something else than a file.
fn read_made(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match path.symlink_metadata() {
        Ok(made) if made.is_file() && made.len() > 0 => {
            if made.len() > MAX_SAVED_BYTES {
                return Err(io::ErrorKind::FileTooLarge.into());
            }
            fs::read(path).map(Some)
        }
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(None),
    }
}

fn mismatch(command: &Command) -> Error {
    Error::InvalidRequest(format!("arguments of command {:?}", command.name))
}

/// Waits until the program ends or `is_over`.
fn finish(
    child: &Mutex<Child>,
    mut is_over: impl FnMut() -> bool,
) -> std::result::Result<String, Text> {
    let output = lock(child).stdout.take().ok_or_else(texts::no_output)?;
    let (sender, receiver) = mpsc::channel();
    // A descendant can keep the pipe open after the program is killed, so the reader is not joined.
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let read = output.take(MAX_OUTPUT_BYTES + 1).read_to_end(&mut bytes);
        let _ = sender.send(read.map(|_| bytes));
    });
    let bytes = loop {
        match receiver.recv_timeout(OUTPUT_POLL) {
            Ok(bytes) => break bytes?,
            Err(RecvTimeoutError::Timeout) if !is_over() => {}
            Err(RecvTimeoutError::Timeout) => return Err(texts::timed_out()),
            Err(RecvTimeoutError::Disconnected) => return Err(texts::no_output()),
        }
    };
    if bytes.len() as u64 > MAX_OUTPUT_BYTES {
        return Err(texts::too_much_output());
    }
    loop {
        let status = lock(child).try_wait()?;
        match status {
            Some(status) if status.success() => {
                return String::from_utf8(bytes)
                    .map_err(|error| texts::not_utf8(&error.to_string()));
            }
            Some(status) => return Err(texts::command_failed(&status.to_string())),
            None if is_over() => return Err(texts::timed_out()),
            None => sleep(EXIT_POLL),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::{Folder, Turns};

    fn command(program: &str, args: Vec<Argument>) -> Command {
        Command {
            name: "test".into(),
            program: program.into(),
            places: Vec::new(),
            args,
            folder: Folder::Artifacts,
            turns: None,
        }
    }

    fn call(args: Vec<Argument>, values: &[&str]) -> Result<CommandCall> {
        let values = values.iter().map(|value| (*value).to_owned()).collect();
        let place = Place::new("/data".into(), Vec::new());
        let programs = Arc::default();
        let command = command("test", args);
        CommandCall::new(&command, None, values, place, "/work".into(), programs)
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
        for output in ["../a.wav", "/a.wav", "", "a/../../b.wav"] {
            assert!(call(vec![Argument::Output], &[output]).is_err(), "{output}");
        }
    }

    #[test]
    fn a_text_never_becomes_an_option_of_its_own() {
        let args = |text: &str| {
            let call = call(vec![Argument::Text("--say=".into())], &[text])?;
            let args = call.args.into_iter().map(|arg| match arg {
                Value::Text(text) => text,
                other => panic!("{other:?}"),
            });
            Ok::<_, Error>(args.collect::<Vec<_>>())
        };
        for text in ["-o /tmp/x", "--help", "$(id)", "a b\"c"] {
            assert_eq!(args(text).unwrap(), [format!("--say={text}")]);
        }
        assert!(args("").unwrap().is_empty());
        let long = "a".repeat(MAX_TEXT_BYTES + 1);
        for text in ["a\0", "a\nb", &long] {
            assert!(args(text).is_err());
        }
    }

    #[cfg(unix)]
    fn run(program: &str, args: Vec<Value>, folder: PathBuf) -> std::result::Result<String, Text> {
        let work = tempfile::tempdir().unwrap();
        let call = CommandCall {
            command: command(program, Vec::new()),
            chosen: None,
            args,
            place: Place::new(folder, Vec::new()),
            work: work.path().join("work"),
            programs: Arc::default(),
        };
        let result = call.run(Duration::from_millis(300), || true);
        assert_eq!(fs::read_dir(&call.work).unwrap().count(), 0);
        result
    }

    /// A program that logs its runs. `then` sees the number of the run as `$run` and the output as `$1`.
    #[cfg(unix)]
    struct Script {
        dir: TempDir,
        name: &'static str,
        programs: Arc<Programs>,
    }

    #[cfg(unix)]
    impl Script {
        fn new(name: &'static str, then: &str) -> Self {
            use std::os::unix::fs::PermissionsExt;
            let dir = tempfile::tempdir().unwrap();
            let log = dir.path().join("log");
            let text = format!(
                "#!/bin/sh\necho start >> '{0}'\nrun=$(grep -c start '{0}')\n{then}\ncode=$?\necho end >> '{0}'\nexit $code\n",
                log.display()
            );
            let path = dir.path().join(name);
            fs::write(&path, text).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
            Self {
                dir,
                name,
                programs: Arc::default(),
            }
        }

        fn call(&self, turns: Turns, output: &str) -> CommandCall {
            let mut command = command(self.name, vec![Argument::Output]);
            command.turns = Some(turns);
            let place = Place::new(self.dir.path().join("made"), Vec::new());
            let work = self.dir.path().join("work");
            let chosen = Some(self.dir.path().join(self.name));
            let values = vec![output.to_owned()];
            CommandCall::new(&command, chosen, values, place, work, self.programs.clone()).unwrap()
        }

        fn log(&self) -> String {
            let log = fs::read_to_string(self.dir.path().join("log"));
            log.unwrap_or_default().replace('\n', " ")
        }

        /// The files that are left in a folder and those in it.
        fn left(&self, folder: &str) -> Vec<String> {
            let files = fs::read_dir(self.dir.path().join(folder)).unwrap();
            let names = files.map(|file| file.unwrap().file_name().into_string().unwrap());
            names.collect()
        }
    }

    #[cfg(unix)]
    const TURNS: Turns = Turns {
        pause_ms: 100,
        limit_ms: 2_000,
        idle_ms: 300,
        attempts: 3,
    };
    #[cfg(unix)]
    const LIMIT: Duration = Duration::from_secs(30);

    #[cfg(unix)]
    #[test]
    fn a_program_that_crashes_or_hangs_is_run_again_after_a_pause() {
        let then = "case $run in 1) echo half > $1; kill -SEGV $$;; 2) exec sleep 60;; 3) echo half > $1; exec sleep 60;; *) echo whole > $1;; esac";
        let script = Script::new("crashes", then);
        let turns = Turns {
            limit_ms: 1_000,
            attempts: 4,
            ..TURNS
        };
        let start = Instant::now();
        assert_eq!(
            script.call(turns, "a/b.wav").run(LIMIT, || true).unwrap(),
            ""
        );
        // The third run is ended before its limit, since its file does not change anymore.
        let passed = start.elapsed().as_millis();
        assert!((1_600..2_300).contains(&passed), "{passed}");
        assert_eq!(script.log(), "start start start start end ");
        let made = script.dir.path().join("made/a/b.wav");
        assert_eq!(fs::read_to_string(made).unwrap(), "whole\n");
        assert_eq!(script.left("made/a"), ["b.wav"]);
        assert!(script.left("work").is_empty());

        script.call(turns, "a/b.wav").run(LIMIT, || true).unwrap();
        assert_eq!(script.log().matches("start").count(), 4, "it is there");
    }

    #[cfg(unix)]
    #[test]
    fn no_program_outlives_the_host_or_starts_after_it() {
        let script = Script::new("stays", "exec sleep 60");
        let turns = Turns {
            limit_ms: 60_000,
            ..TURNS
        };
        let start = Instant::now();
        std::thread::scope(|scope| {
            let run = scope.spawn(|| script.call(turns, "a").run(LIMIT, || true));
            while script.log().is_empty() {
                sleep(EXIT_POLL);
            }
            script.programs.stop();
            assert!(run.join().unwrap().is_err());
        });
        assert!(start.elapsed() < Duration::from_secs(10));
        assert_eq!(script.log(), "start ");
        assert!(lock(&script.programs.running).children.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn nobody_starts_a_program_that_is_not_wanted_anymore() {
        let script = Script::new("late", "false");
        let is_wanted = || script.log().is_empty();
        std::thread::scope(|scope| {
            for name in ["a", "b", "c"] {
                let run = || script.call(TURNS, name).run(LIMIT, is_wanted);
                scope.spawn(move || assert!(run().is_err()));
            }
        });
        assert_eq!(script.log(), "start end ", "neither a retry nor the others");
        script.programs.stop();
        assert!(script.call(TURNS, "d").run(LIMIT, || true).is_err());
        assert_eq!(script.log(), "start end ");
    }

    #[cfg(unix)]
    #[test]
    fn nothing_is_left_of_a_program_that_never_succeeds() {
        for (name, then, reason) in [
            ("fails", "echo half > $1; false", "1"),
            ("forgets", "true", "no file"),
            ("empties", ": > $1", "no file"),
            ("links", "ln -s /etc/hosts $1", "no file"),
        ] {
            let script = Script::new(name, then);
            let error = script.call(TURNS, "a.wav").run(LIMIT, || true).unwrap_err();
            assert!(error.get("en").contains(reason), "{name}: {error:?}");
            assert_eq!(script.log().matches("start").count(), 3, "{name}");
            assert!(script.left("made").is_empty(), "{name}");
            assert!(script.left("work").is_empty(), "{name}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_program_takes_turns_and_a_missing_one_fails_at_once() {
        let script = Script::new("alone", "echo $run > $1; sleep 0.05");
        let start = Instant::now();
        std::thread::scope(|scope| {
            for name in ["a", "b", "c", "c"] {
                scope.spawn(|| script.call(TURNS, name).run(LIMIT, || true).unwrap());
            }
        });
        assert_eq!(script.log(), "start end start end start end ");
        assert!(start.elapsed() >= Duration::from_millis(350));

        let mut missing = script.call(TURNS, "d");
        missing.chosen = Some(script.dir.path().join("missing"));
        let error = missing.run(LIMIT, || true).unwrap_err();
        assert!(error.get("en").contains("“alone”"), "{error:?}");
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

//! One process at a time works on the data of the app. While that is the app, commands of other processes
//! go to it, so everybody sees what they change at once.

use std::fs::{self, File, TryLockError};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};
use std::thread;
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tracing::{info, warn};
use viiiv_core::ClientId;
use viiiv_plugin_host::Text;

use crate::command::{Command, Failure, run};
use crate::desk::{Desk, Reported};
use crate::private::save_private;
use crate::texts;

const LOCK_FILE: &str = "host.lock";
/// Says where the app listens. Whoever can read it may do what the person at this PC may do.
const ADDRESS_FILE: &str = "host.json";
/// An export of another command may take this long.
const MAX_WAIT: Duration = Duration::from_secs(30);
const RETRY_INTERVAL: Duration = Duration::from_millis(100);
const SERVE_INTERVAL: Duration = Duration::from_secs(1);
/// How long the other side may take for a line that needs no work.
const LINE_LIMIT: Duration = Duration::from_secs(10);
/// Commands that are answered at the same time. Others are turned away, and `perform` tries again.
const MAX_CONNECTIONS: usize = 16;
const MAX_TOKEN_BYTES: u64 = 256;
const MAX_COMMAND_BYTES: u64 = 64 << 20;
const READY: &str = "ready";

#[derive(Serialize, Deserialize)]
struct Address {
    port: u16,
    token: String,
}

/// Nobody else works on the data in `dir` while this is held. The system gives it back after a crash.
pub struct Claim {
    dir: PathBuf,
    _lock: File,
}

impl Claim {
    /// Waits while commands of other processes work on `dir`, which nothing else may touch before.
    /// Nothing if another app has it, since that may never end, or if the folder cannot be locked.
    pub fn wait(dir: &Path) -> Option<Self> {
        loop {
            match Self::take(dir) {
                Ok(Some(claim)) => return Some(claim),
                Ok(None) if connect(dir).is_some() => {
                    warn!("another app works on the same data");
                    return None;
                }
                Ok(None) => thread::sleep(RETRY_INTERVAL),
                Err(error) => {
                    warn!(kind = ?error.kind(), "data not locked");
                    return None;
                }
            }
        }
    }

    /// Nothing if another process has it.
    fn take(dir: &Path) -> io::Result<Option<Self>> {
        fs::create_dir_all(dir)?;
        let mut options = File::options();
        let options = options.write(true).create(true).truncate(false);
        let lock = options.open(dir.join(LOCK_FILE))?;
        match lock.try_lock() {
            Ok(()) => {
                // Whoever has left it does not listen anymore.
                let _ = fs::remove_file(dir.join(ADDRESS_FILE));
                Ok(Some(Self {
                    dir: dir.to_owned(),
                    _lock: lock,
                }))
            }
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(error)) => Err(error),
        }
    }

    /// Answers other processes until the desk is gone.
    fn serve(&self, desk: &Weak<Desk>) -> io::Result<()> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let mut token = [0; 32];
        getrandom::fill(&mut token).map_err(io::Error::other)?;
        let address = Address {
            port: listener.local_addr()?.port(),
            token: URL_SAFE_NO_PAD.encode(token),
        };
        let json = serde_json::to_vec(&address)?;
        save_private(&self.dir.join(ADDRESS_FILE), &json)?;
        info!("commands are taken");
        let token: Arc<str> = address.token.into();
        let connections = Arc::new(());
        for stream in listener.incoming() {
            let Some(desk) = desk.upgrade() else {
                break;
            };
            let Ok(stream) = stream else {
                // Such as without free file handles, which would fail again at once.
                thread::sleep(RETRY_INTERVAL);
                continue;
            };
            let (token, connection) = (token.clone(), connections.clone());
            if Arc::strong_count(&connection) > MAX_CONNECTIONS + 1 {
                warn!("too many commands at the same time");
                continue;
            }
            thread::spawn(move || {
                let _connection = connection;
                if let Err(error) = answer(&stream, &token, &desk) {
                    warn!(kind = ?error.kind(), "command not answered");
                }
            });
        }
        Ok(())
    }
}

/// The client of every command. Undo of the app does not take back what a command has done.
fn author() -> ClientId {
    "cli".to_owned().into()
}

fn answer(stream: &TcpStream, token: &str, desk: &Arc<Desk>) -> io::Result<()> {
    stream.set_read_timeout(Some(LINE_LIMIT))?;
    let mut reader = BufReader::new(stream);
    if !is_same(
        read_line(&mut reader, MAX_TOKEN_BYTES)?.as_bytes(),
        token.as_bytes(),
    ) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    write_line(stream, READY)?;
    let command = read_line(&mut reader, MAX_COMMAND_BYTES)?;
    let answer = match serde_json::from_str::<Command>(&command) {
        Ok(command) => run(desk, &author(), command),
        Err(_) => Err(texts::not_understood().into()),
    };
    write_line(stream, &serde_json::to_string(&answer)?)
}

/// Takes the same time wherever they differ.
fn is_same(a: &[u8], b: &[u8]) -> bool {
    let differing = a.iter().zip(b).fold(0, |all, (a, b)| all | (a ^ b));
    a.len() == b.len() && differing == 0
}

fn read_line(reader: &mut impl BufRead, max: u64) -> io::Result<String> {
    let mut line = String::new();
    reader.take(max).read_line(&mut line)?;
    if line.pop() == Some('\n') {
        Ok(line)
    } else {
        Err(io::ErrorKind::UnexpectedEof.into())
    }
}

fn write_line(mut stream: &TcpStream, line: &str) -> io::Result<()> {
    stream.write_all(line.as_bytes())?;
    stream.write_all(b"\n")
}

/// Lets other processes send their commands to `desk`.
/// Without a claim, which `Claim::wait` gives, that begins once the other app on the same data is gone.
pub fn take_commands(desk: &Arc<Desk>, dir: PathBuf, claim: Option<Claim>) {
    let desk = Arc::downgrade(desk);
    thread::spawn(move || {
        let mut claim = claim;
        while desk.strong_count() > 0 {
            if let Some(claim) = &claim {
                match claim.serve(&desk) {
                    Ok(()) => return,
                    // It keeps the claim, so that no command works on the data next to the app.
                    Err(error) => warn!(kind = ?error.kind(), "commands are not taken"),
                }
            } else {
                match Claim::take(&dir) {
                    Ok(taken) => claim = taken,
                    Err(error) => {
                        warn!(kind = ?error.kind(), "commands are not taken");
                        return;
                    }
                }
                if claim.is_some() {
                    continue;
                }
            }
            thread::sleep(SERVE_INTERVAL);
        }
    });
}

/// Does `command` in the app if it runs, or else with the desk that `open` makes.
pub fn perform(
    dir: &Path,
    open: impl FnOnce() -> Reported<Arc<Desk>>,
    command: Command,
) -> Result<Value, Failure> {
    let start = Instant::now();
    loop {
        if let Some(claim) = Claim::take(dir).map_err(Text::from)? {
            let desk = open()?;
            let answer = run(&desk, &author(), command);
            desk.close();
            drop(claim);
            return answer;
        }
        if let Some(stream) = connect(dir) {
            return send(&stream, &command).unwrap_or_else(|_| Err(texts::app_gone().into()));
        }
        // Another command is at work, or the app starts or ends.
        if start.elapsed() > MAX_WAIT {
            return Err(texts::host_in_use().into());
        }
        thread::sleep(RETRY_INTERVAL);
    }
}

/// Nothing if no app is there. A process that got the port of a former app does not answer like this.
fn connect(dir: &Path) -> Option<TcpStream> {
    let address = fs::read(dir.join(ADDRESS_FILE)).ok()?;
    let address: Address = serde_json::from_slice(&address).ok()?;
    let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, address.port)).ok()?;
    stream.set_read_timeout(Some(LINE_LIMIT)).ok()?;
    write_line(&stream, &address.token).ok()?;
    // The app sends nothing more before it has the command, so nothing is lost in the buffer.
    let ready = read_line(&mut BufReader::new(&stream), MAX_TOKEN_BYTES).ok()?;
    (ready == READY).then_some(stream)
}

fn send(stream: &TcpStream, command: &Command) -> io::Result<Result<Value, Failure>> {
    write_line(stream, &serde_json::to_string(command)?)?;
    // An export takes as long as it takes.
    stream.set_read_timeout(None)?;
    let answer = read_line(&mut BufReader::new(stream), u64::MAX)?;
    Ok(serde_json::from_str(&answer)?)
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    const WAIT: Duration = Duration::from_secs(20);

    fn wait_until(is_done: impl Fn() -> bool) {
        let deadline = Instant::now() + WAIT;
        while !is_done() {
            assert!(Instant::now() < deadline, "nothing happened");
            thread::sleep(Duration::from_millis(5));
        }
    }

    fn app(dir: &Path) -> Arc<Desk> {
        let desk = Arc::new(Desk::new(dir.to_owned()));
        take_commands(&desk, dir.to_owned(), Claim::wait(dir));
        desk
    }

    fn ask(dir: &Path) -> Result<Value, Failure> {
        let own = || panic!("the app has the data");
        perform(dir, own, Command::Projects)
    }

    #[test]
    fn an_app_waits_for_a_command_but_not_for_another_app() {
        let dir = tempfile::tempdir().unwrap();
        let command = Claim::take(dir.path()).unwrap().unwrap();
        let (sender, claims) = mpsc::channel();
        let path = dir.path().to_owned();
        thread::spawn(move || sender.send(Claim::wait(&path)));
        let early = claims.recv_timeout(RETRY_INTERVAL * 3);
        assert!(early.is_err(), "the command is still at work");
        drop(command);
        let claim = claims.recv_timeout(WAIT).unwrap();
        assert!(claim.is_some());

        let first = Arc::new(Desk::new(dir.path().to_owned()));
        take_commands(&first, dir.path().to_owned(), claim);
        wait_until(|| connect(dir.path()).is_some());
        assert!(Claim::wait(dir.path()).is_none());
    }

    #[test]
    fn an_app_that_cannot_listen_keeps_the_data_and_tries_again() {
        let dir = tempfile::tempdir().unwrap();
        let claim = Claim::wait(dir.path());
        // The address cannot replace a folder.
        fs::create_dir(dir.path().join(ADDRESS_FILE)).unwrap();
        let desk = Arc::new(Desk::new(dir.path().to_owned()));
        take_commands(&desk, dir.path().to_owned(), claim);
        thread::sleep(RETRY_INTERVAL * 3);
        assert!(Claim::take(dir.path()).unwrap().is_none());
        fs::remove_dir(dir.path().join(ADDRESS_FILE)).unwrap();
        ask(dir.path()).unwrap();
    }

    #[test]
    fn only_some_connections_are_answered_at_the_same_time() {
        let dir = tempfile::tempdir().unwrap();
        let _desk = app(dir.path());
        wait_until(|| connect(dir.path()).is_some());
        let mut silent = Vec::new();
        while let Some(stream) = connect(dir.path()) {
            silent.push(stream);
            assert!(silent.len() <= MAX_CONNECTIONS);
        }
        assert!(silent.len() >= MAX_CONNECTIONS - 2, "{}", silent.len());
        drop(silent);
        ask(dir.path()).unwrap();
    }
}

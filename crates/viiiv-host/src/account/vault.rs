use std::fs::{self, File};
use std::io;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::private::save_private;

/// Another request may take a moment to arrive.
const MARGIN: Duration = Duration::from_mins(1);

/// Never shown, so it has no `Debug`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Token(String);

impl Token {
    /// Only for the header of a request.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Plan {
    Pro,
    /// A plan that this version does not know gives nothing more.
    #[serde(other)]
    Free,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct User {
    pub(crate) id: String,
    pub(crate) email: String,
    pub(crate) plan: Plan,
}

/// What the cloud answers to a sign-in and to a refresh.
#[derive(Deserialize)]
pub(crate) struct Issued {
    access_token: Token,
    expires_in: u64,
    pub(crate) refresh_token: Token,
    refresh_expires_in: u64,
    user: User,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Session {
    pub(crate) user: User,
    pub(crate) access_token: Token,
    access_expires_at: u64,
    pub(crate) refresh_token: Token,
    refresh_expires_at: u64,
}

/// What the cloud answers to a request for a token of the relay.
#[derive(Deserialize)]
pub(crate) struct IssuedPass {
    relay_token: Token,
    expires_in: u64,
}

/// Lets the Host of one user into the official relay, and does nothing else. It is never saved.
pub(crate) struct RelayPass {
    user: String,
    pub(crate) token: Token,
    expires_at: u64,
}

impl RelayPass {
    pub(crate) fn new(user: String, issued: IssuedPass) -> Self {
        Self {
            user,
            token: issued.relay_token,
            expires_at: now().saturating_add(issued.expires_in),
        }
    }

    pub(crate) fn is_fresh_for(&self, user: &str) -> bool {
        self.user == user && is_fresh(self.expires_at)
    }
}

fn is_fresh(expires_at: u64) -> bool {
    expires_at > now().saturating_add(MARGIN.as_secs())
}

fn now() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.unwrap_or_default().as_secs()
}

impl Session {
    pub(crate) fn is_fresh(&self) -> bool {
        is_fresh(self.access_expires_at)
    }
}

impl From<Issued> for Session {
    fn from(issued: Issued) -> Self {
        let now = now();
        Self {
            user: issued.user,
            access_token: issued.access_token,
            access_expires_at: now.saturating_add(issued.expires_in),
            refresh_token: issued.refresh_token,
            refresh_expires_at: now.saturating_add(issued.refresh_expires_in),
        }
    }
}

/// The session on this PC. The file must be out of reach of plugins and projects.
pub(crate) struct Vault {
    path: PathBuf,
}

/// Lets go of the vault when it is dropped.
pub(crate) struct Unlocked<'a> {
    vault: &'a Vault,
    _lock: File,
}

impl Vault {
    pub(crate) fn new(path: PathBuf) -> Self {
        Self { path }
    }

    /// Waits for another viiiv on this PC, since using a refresh token twice ends the session.
    pub(crate) fn unlock(&self) -> io::Result<Unlocked<'_>> {
        if let Some(folder) = self.path.parent() {
            fs::create_dir_all(folder)?;
        }
        let path = self.path.with_extension("lock");
        let file = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(path)?;
        file.lock()?;
        Ok(Unlocked {
            vault: self,
            _lock: file,
        })
    }

    /// A damaged file counts as signed out.
    pub(crate) fn read(&self) -> io::Result<Option<Session>> {
        match fs::read(&self.path) {
            Ok(json) => Ok(serde_json::from_slice(&json).ok()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }
}

impl Unlocked<'_> {
    pub(crate) fn read(&self) -> io::Result<Option<Session>> {
        self.vault.read()
    }

    pub(crate) fn save(&self, session: &Session) -> io::Result<()> {
        save_private(&self.vault.path, &serde_json::to_vec_pretty(session)?)
    }

    pub(crate) fn clear(&self) -> io::Result<()> {
        match fs::remove_file(&self.vault.path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }
}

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
    /// Only for the header or the body of a request.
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

/// What the sign-in server knows this app as. A refresh token works only for the one that it was made for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Client {
    #[serde(rename = "viiiv-desktop")]
    Desktop,
    #[serde(rename = "viiiv-mobile")]
    Mobile,
}

impl Client {
    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::Desktop => "viiiv-desktop",
            Self::Mobile => "viiiv-mobile",
        }
    }
}

/// What the sign-in server answers to a sign-in and to a refresh.
#[derive(Deserialize)]
pub(crate) struct Issued {
    access_token: Token,
    expires_in: u64,
    refresh_token: Token,
    user: User,
}

impl Issued {
    pub(crate) fn split(self, client: Client) -> (Session, Pass) {
        let session = Session {
            client,
            user: self.user,
            refresh_token: self.refresh_token,
        };
        let pass = Pass {
            token: self.access_token,
            expires_at: now().saturating_add(self.expires_in),
            is_refused_for_plan: false,
        };
        (session, pass)
    }
}

/// All that is saved.
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Session {
    pub(crate) client: Client,
    pub(crate) user: User,
    pub(crate) refresh_token: Token,
}

/// Lets the person into one server for a while. It is never saved.
pub(crate) struct Pass {
    pub(crate) token: Token,
    expires_at: u64,
    /// The API wants a subscription, although the token was just renewed.
    pub(crate) is_refused_for_plan: bool,
}

impl Pass {
    pub(crate) fn is_fresh(&self) -> bool {
        self.expires_at > now().saturating_add(MARGIN.as_secs())
    }
}

fn now() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.unwrap_or_default().as_secs()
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

    /// Waits for another viiiv on this PC, since using a refresh token twice ends every session of the person.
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

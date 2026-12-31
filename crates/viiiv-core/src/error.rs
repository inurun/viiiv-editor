use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use crate::model::RowId;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug)]
pub enum Error {
    Io(io::Error),
    Corrupt {
        path: PathBuf,
        reason: String,
    },
    InUse(PathBuf),
    /// Something else has written the file, and what it wrote has to be taken in first.
    Changed(PathBuf),
    InvalidNamespace(String),
    InvalidTime {
        start: u32,
        end: u32,
    },
    /// A section has no time.
    NotALine(RowId),
    MissingRow(RowId),
    NothingToCommit,
}

impl Error {
    pub(crate) fn corrupt(path: &Path, reason: impl fmt::Display) -> Self {
        Self::Corrupt {
            path: path.to_owned(),
            reason: reason.to_string(),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => error.fmt(f),
            Self::Corrupt { path, reason } => write!(f, "{}: {reason}", path.display()),
            Self::InUse(path) => write!(f, "{}: in use by another process", path.display()),
            Self::Changed(path) => write!(f, "{}: changed by another program", path.display()),
            Self::InvalidNamespace(name) => write!(f, "invalid namespace: {name:?}"),
            Self::InvalidTime { start, end } => {
                write!(f, "a line that starts at {start} ms cannot end at {end} ms")
            }
            Self::NotALine(id) => write!(f, "row {id} is a section, which has no time"),
            Self::MissingRow(id) => write!(f, "row {id} does not exist"),
            Self::NothingToCommit => f.write_str("nothing to commit"),
        }
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

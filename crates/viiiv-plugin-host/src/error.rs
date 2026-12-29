use std::fmt;
use std::io;

use crate::ui::Flaw;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Timeout,
    OutOfMemory,
    /// Larger than the limit, or not valid for its type.
    InvalidResult,
    Trap,
}

#[derive(Debug)]
pub enum Error {
    Io(io::Error),
    Core(viiiv_core::Error),
    /// The file is not a component of the plugin world, or it imports something.
    InvalidComponent(String),
    InvalidManifest(String),
    /// Another installed plugin already uses the named id or namespace.
    Taken(String),
    InvalidOrigin(String),
    InvalidCatalog(String),
    Download(String),
    /// The downloaded file is not the one that the catalog names.
    Changed,
    InvalidUi {
        flaw: Flaw,
        node: String,
    },
    InvalidRequest(String),
    /// The plugin does not show anything there, or not about such a row.
    NoView,
    /// The manifest declares the capability, but the user has not approved it.
    Unapproved(String),
    /// The error that the plugin itself returned.
    Refused(String),
    Failed(Failure),
    /// The rows of one call exceed what a plugin may be given.
    InputTooLarge,
    Busy,
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Timeout => "exceeded the time limit",
            Self::OutOfMemory => "exceeded the memory limit",
            Self::InvalidResult => "returned too much or malformed data",
            Self::Trap => "crashed",
        })
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => error.fmt(f),
            Self::Core(error) => error.fmt(f),
            Self::InvalidComponent(reason) => write!(f, "invalid component: {reason}"),
            Self::InvalidManifest(reason) => write!(f, "invalid manifest: {reason}"),
            Self::Taken(name) => write!(f, "already used by another plugin: {name}"),
            Self::InvalidOrigin(origin) => {
                write!(f, "not of the form http://<host>:<port>: {origin:?}")
            }
            Self::InvalidCatalog(reason) => write!(f, "invalid catalog: {reason}"),
            Self::Download(reason) => write!(f, "download failed: {reason}"),
            Self::Changed => f.write_str("the file does not match its SHA-256"),
            Self::InvalidUi { flaw, node } => write!(f, "invalid UI tree: {flaw:?} at {node:?}"),
            Self::InvalidRequest(reason) => write!(f, "invalid request: {reason}"),
            Self::NoView => f.write_str("plugin shows nothing here"),
            Self::Unapproved(name) => write!(f, "capability not approved: {name}"),
            Self::Refused(reason) => f.write_str(reason),
            Self::Failed(failure) => write!(f, "plugin {failure}"),
            Self::InputTooLarge => f.write_str("rows are too large for a plugin"),
            Self::Busy => f.write_str("plugin has too many calls waiting"),
        }
    }
}

impl Error {
    /// Names the error without its details, which may hold text of a script.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Io(_) => "io",
            Self::Core(_) => "core",
            Self::InvalidComponent(_) => "invalid-component",
            Self::InvalidManifest(_) => "invalid-manifest",
            Self::Taken(_) => "taken",
            Self::InvalidOrigin(_) => "invalid-origin",
            Self::InvalidCatalog(_) => "invalid-catalog",
            Self::Download(_) => "download",
            Self::Changed => "changed",
            Self::InvalidUi { .. } => "invalid-ui",
            Self::InvalidRequest(_) => "invalid-request",
            Self::NoView => "no-view",
            Self::Unapproved(_) => "unapproved",
            Self::Refused(_) => "refused",
            Self::Failed(Failure::Timeout) => "timeout",
            Self::Failed(Failure::OutOfMemory) => "out-of-memory",
            Self::Failed(Failure::InvalidResult) => "invalid-result",
            Self::Failed(Failure::Trap) => "trap",
            Self::InputTooLarge => "input-too-large",
            Self::Busy => "busy",
        }
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<viiiv_core::Error> for Error {
    fn from(error: viiiv_core::Error) -> Self {
        Self::Core(error)
    }
}

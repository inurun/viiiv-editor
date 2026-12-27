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
    InvalidUi {
        flaw: Flaw,
        node: String,
    },
    InvalidRequest(String),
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
            Self::InvalidUi { flaw, node } => write!(f, "invalid UI tree: {flaw:?} at {node:?}"),
            Self::InvalidRequest(reason) => write!(f, "invalid request: {reason}"),
            Self::Unapproved(name) => write!(f, "capability not approved: {name}"),
            Self::Refused(reason) => f.write_str(reason),
            Self::Failed(failure) => write!(f, "plugin {failure}"),
            Self::InputTooLarge => f.write_str("rows are too large for a plugin"),
            Self::Busy => f.write_str("plugin has too many calls waiting"),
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

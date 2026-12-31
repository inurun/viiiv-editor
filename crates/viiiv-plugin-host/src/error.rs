use std::fmt;
use std::io;

use crate::text::Text;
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
    /// The catalog has no signature, or one that does not belong to it or to the key of this app.
    Unsigned,
    Download(Text),
    /// The downloaded file is not the one that the catalog names.
    Changed,
    InvalidUi {
        flaw: Flaw,
        node: String,
    },
    /// A flaw of the plugin, in English for whoever makes it.
    InvalidRequest(String),
    /// What a person asked for is not possible.
    Denied(Text),
    /// The plugin does not show anything there, or not about such a row.
    NoView,
    /// The manifest declares the capability, but the user has not approved it.
    Unapproved(String),
    /// The error that the plugin itself returned.
    Refused(Text),
    Failed(Failure),
    /// The rows of one call exceed what a plugin may be given.
    InputTooLarge,
    Busy,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        Text::from(self).fmt(f)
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
            Self::Unsigned => "unsigned",
            Self::Download(_) => "download",
            Self::Changed => "changed",
            Self::InvalidUi { .. } => "invalid-ui",
            Self::InvalidRequest(_) => "invalid-request",
            Self::Denied(_) => "denied",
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

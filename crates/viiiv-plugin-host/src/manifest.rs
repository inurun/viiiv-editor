use std::collections::{BTreeSet, HashSet};
use std::fmt;
use std::path::Path;

use semver::Version;
use serde::{Deserialize, Serialize};
use viiiv_core::Namespace;

use crate::bindings::exports::viiiv::plugin::api;
use crate::error::{Error, Result};
use crate::folder::is_portable_name;
use crate::http::{Endpoint, Method, Origin, Route};
use crate::keys::Keys;
use crate::surface::{Scope, Surface};
use crate::text::{Text, is_shown};

const OFFICIAL_PREFIX: &str = "viiiv.";

const SHELLS: [&str; 20] = [
    "ash",
    "bash",
    "busybox",
    "cmd",
    "csh",
    "dash",
    "elvish",
    "fish",
    "ksh",
    "mksh",
    "nu",
    "powershell",
    "powershell_ise",
    "pwsh",
    "sh",
    "tcsh",
    "toybox",
    "wsl",
    "xonsh",
    "zsh",
];

/// They start the program that their arguments name, so they would hide it from the checks.
const LAUNCHERS: [&str; 45] = [
    "arch",
    "bwrap",
    "caffeinate",
    "chroot",
    "chrt",
    "conhost",
    "doas",
    "env",
    "expect",
    "find",
    "firejail",
    "flock",
    "forfiles",
    "genv",
    "gfind",
    "gnice",
    "gnohup",
    "gstdbuf",
    "gtimeout",
    "gxargs",
    "ionice",
    "nice",
    "nohup",
    "nsenter",
    "parallel",
    "pkexec",
    "runas",
    "runuser",
    "script",
    "setarch",
    "setpriv",
    "setsid",
    "stdbuf",
    "strace",
    "su",
    "sudo",
    "systemd-run",
    "taskset",
    "time",
    "timeout",
    "unbuffer",
    "unshare",
    "watch",
    "winpty",
    "xargs",
];

/// They run whatever is in the file that they are given.
const INTERPRETERS: [&str; 45] = [
    "awk",
    "bun",
    "cscript",
    "deno",
    "dotnet",
    "elixir",
    "erl",
    "escript",
    "gawk",
    "groovy",
    "guile",
    "irb",
    "java",
    "javaw",
    "jruby",
    "jshell",
    "julia",
    "lua",
    "luajit",
    "mawk",
    "mshta",
    "nawk",
    "node",
    "nodejs",
    "npx",
    "osascript",
    "perl",
    "php",
    "py",
    "pypy",
    "python",
    "pythonw",
    "pyw",
    "racket",
    "rscript",
    "ruby",
    "rubyw",
    "rundll32",
    "scala",
    "tclsh",
    "ts-node",
    "tsx",
    "uv",
    "wish",
    "wscript",
];

/// Variants under which systems install the same program, besides versions.
const VARIANTS: [&str; 6] = ["", "dbg", "debug", "lts", "preview", "static"];

/// A person has to be able to read all that is approved.
const MAX_CAPABILITIES: usize = 32;
const MAX_ROUTES: usize = 32;
const MAX_ARGUMENTS: usize = 64;
const MAX_CHOICES: usize = 64;
const MAX_PLACES: usize = 8;
const MAX_PAUSE_MS: u32 = 60_000;
const MAX_LIMIT_MS: u32 = 300_000;
const MAX_ATTEMPTS: u32 = 5;
const MAX_ARGUMENT_CHARS: usize = 500;
const MAX_NAME_BYTES: usize = 100;
const MAX_SHORTCUTS: usize = 32;
const MAX_TITLE_CHARS: usize = 60;
const MAX_DESCRIPTION_CHARS: usize = 200;
const MAX_ACTION_CHARS: usize = 500;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct PluginId(String);

impl PluginId {
    const MAX_BYTES: usize = 100;

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for PluginId {
    type Error = Error;

    fn try_from(id: String) -> Result<Self> {
        let is_valid = id.len() <= Self::MAX_BYTES
            && id.contains('.')
            && id.split('.').all(is_id_part)
            && is_portable_name(&id);
        if is_valid {
            Ok(Self(id))
        } else {
            Err(Error::InvalidManifest(format!("id {id:?}")))
        }
    }
}

impl From<PluginId> for String {
    fn from(id: PluginId) -> Self {
        id.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Tier {
    BuiltIn,
    Official,
    Verified,
    ThirdParty,
}

impl Tier {
    /// Only plugins from the maintainers of the app may have an official id, and they must have one.
    pub(crate) fn check(self, id: &PluginId) -> Result<()> {
        let is_official = matches!(self, Self::BuiltIn | Self::Official);
        if is_official == id.as_str().starts_with(OFFICIAL_PREFIX) {
            return Ok(());
        }
        let reason = format!("id {:?} for a {self:?} plugin", id.as_str());
        Err(Error::InvalidManifest(reason))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Folder {
    Artifacts,
    PluginData,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Argument {
    Literal(String),
    Choice(Vec<String>),
    Path,
    /// What the argument starts with.
    Text(String),
    Output,
}

/// For a program that runs only once at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Turns {
    pub pause_ms: u32,
    pub limit_ms: u32,
    pub idle_ms: u32,
    pub attempts: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Command {
    pub name: String,
    pub program: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub places: Vec<String>,
    pub args: Vec<Argument>,
    pub folder: Folder,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turns: Option<Turns>,
}

impl Command {
    /// `turns` give a plugin nothing that a person would have to allow.
    fn covers(&self, other: &Self) -> bool {
        let is_same = self.name == other.name
            && self.program == other.program
            && self.folder == other.folder
            && other.places.iter().all(|it| self.places.contains(it))
            && self.args.len() == other.args.len();
        let mut args = self.args.iter().zip(&other.args);
        is_same && args.all(|(old, new)| old.covers(new))
    }

    fn check(&self) -> Result<()> {
        let Self {
            name,
            program,
            places,
            args,
            turns,
            ..
        } = self;
        let invalid = |what: String| Err(Error::InvalidManifest(what));
        if !is_bare_name(name) {
            return invalid(format!("command name {name:?}"));
        }
        if !is_bare_name(program) || is_shell(program) || is_one_of(&LAUNCHERS, program) {
            return invalid(format!("program {program:?}"));
        }
        if places.len() > MAX_PLACES || !places.iter().all(|place| is_place_of(program, place)) {
            return invalid(format!("places of {program:?}"));
        }
        if !turns.as_ref().is_none_or(Turns::is_valid) {
            return invalid(format!("turns of {name:?}"));
        }
        if args.len() > MAX_ARGUMENTS || !args.iter().all(Argument::is_readable) {
            return invalid(format!("arguments of {name:?}"));
        }
        if args.iter().filter(|it| **it == Argument::Output).count() > 1 {
            return invalid(format!("outputs of {name:?}"));
        }
        if !self.may_be(program) {
            return invalid(format!("{program:?} would run anything"));
        }
        Ok(())
    }

    /// Whether the command does no more than it says if the program is one with this file name.
    pub(crate) fn may_be(&self, program: &str) -> bool {
        // The plugin could write the file first, so it would run code that nobody has approved.
        let takes_any = |it: &Argument| matches!(it, Argument::Path | Argument::Text(_));
        let is_open = self.args.iter().any(takes_any);
        !is_shell(program)
            && !is_one_of(&LAUNCHERS, program)
            && !(is_open && is_one_of(&INTERPRETERS, program))
    }

    /// Where the program is on this PC, unless it is in `PATH`.
    pub fn usual_place(&self) -> Option<&Path> {
        let mut places = self.places.iter().map(Path::new);
        // A path for another system would be a relative one here.
        places.find(|place| place.is_absolute() && place.is_file())
    }
}

impl Turns {
    fn is_valid(&self) -> bool {
        self.pause_ms <= MAX_PAUSE_MS
            && (1..=MAX_LIMIT_MS).contains(&self.limit_ms)
            && (1..=MAX_LIMIT_MS).contains(&self.idle_ms)
            && (1..=MAX_ATTEMPTS).contains(&self.attempts)
    }
}

impl Argument {
    fn covers(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Choice(old), Self::Choice(new)) => new.iter().all(|text| old.contains(text)),
            (Self::Choice(old), Self::Literal(new)) => old.contains(new),
            _ => self == other,
        }
    }

    fn is_readable(&self) -> bool {
        let is_shown = |text: &String| is_shown(text, MAX_ARGUMENT_CHARS);
        match self {
            Self::Literal(text) => is_shown(text),
            Self::Choice(texts) => texts.len() <= MAX_CHOICES && texts.iter().all(is_shown),
            // Otherwise a value could be read as an option of its own.
            Self::Text(start) => is_shown(start) && start.len() > 1 && start.ends_with('='),
            Self::Path | Self::Output => true,
        }
    }
}

/// A person approves each declaration as a whole, so a plugin that asks for more must be approved again.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Capability {
    ReadExt(Namespace),
    ManageSettings,
    ReadVoices,
    RunCommand(Command),
    ConnectHttp(Endpoint),
    /// Paths of the viiiv Cloud.
    CallCloud(BTreeSet<String>),
}

impl Capability {
    /// Whether whoever allowed this has allowed all of `other` too.
    pub(crate) fn covers(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::RunCommand(old), Self::RunCommand(new)) => old.covers(new),
            (Self::ConnectHttp(old), Self::ConnectHttp(new)) => old.covers(new),
            (Self::CallCloud(old), Self::CallCloud(new)) => old.is_superset(new),
            _ => self == other,
        }
    }

    pub fn command(&self) -> Option<&Command> {
        match self {
            Self::RunCommand(command) => Some(command),
            Self::ReadExt(_)
            | Self::ManageSettings
            | Self::ReadVoices
            | Self::ConnectHttp(_)
            | Self::CallCloud(_) => None,
        }
    }

    pub(crate) fn endpoint(&self) -> Option<&Endpoint> {
        match self {
            Self::ConnectHttp(endpoint) => Some(endpoint),
            Self::ReadExt(_)
            | Self::ManageSettings
            | Self::ReadVoices
            | Self::RunCommand(_)
            | Self::CallCloud(_) => None,
        }
    }

    pub(crate) fn cloud(&self) -> Option<&BTreeSet<String>> {
        match self {
            Self::CallCloud(paths) => Some(paths),
            Self::ReadExt(_)
            | Self::ManageSettings
            | Self::ReadVoices
            | Self::RunCommand(_)
            | Self::ConnectHttp(_) => None,
        }
    }
}

impl fmt::Display for Capability {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ReadExt(ns) => write!(f, "read-ext {}", ns.as_str()),
            Self::ManageSettings => f.write_str("manage-settings"),
            Self::ReadVoices => f.write_str("read-voices"),
            Self::RunCommand(Command {
                name,
                program,
                places,
                args,
                folder,
                turns: _,
            }) => {
                write!(f, "run-command {name}: {program} {args:?} in {folder:?}")?;
                places.iter().try_for_each(|place| write!(f, " or {place}"))
            }
            Self::ConnectHttp(Endpoint {
                name,
                origin,
                routes,
                has_login,
            }) => {
                write!(f, "connect-http {name}: {origin}")?;
                if *has_login {
                    f.write_str(" with a login")?;
                }
                let mut routes = routes.iter();
                routes.try_for_each(|Route { method, path }| write!(f, " {method:?} {path}"))
            }
            Self::CallCloud(paths) => {
                f.write_str("call-cloud")?;
                paths.iter().try_for_each(|path| write!(f, " {path}"))
            }
        }
    }
}

/// Where the person has to be. Each one includes those after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum When {
    Script,
    Row,
    Line,
}

/// An action that a person can start with keys.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shortcut {
    pub name: String,
    pub title: Text,
    pub description: Option<Text>,
    /// Only a suggestion.
    pub keys: Option<Keys>,
    pub when: When,
    pub surface: Surface,
    pub action: String,
}

impl Shortcut {
    fn check(&self, surfaces: &BTreeSet<Surface>) -> Result<()> {
        let Self {
            name,
            title,
            description,
            keys,
            when,
            surface,
            action,
        } = self;
        let has_subject = match surface.scope() {
            Scope::Line => *when == When::Line,
            Scope::Row => *when != When::Script,
            Scope::Script | Scope::Pc | Scope::Any => true,
        };
        let mut description = description.iter();
        let reason = if name.len() > MAX_NAME_BYTES || !is_id_part(name) {
            "name"
        } else if !title.is_shown(MAX_TITLE_CHARS) {
            "title"
        } else if !description.all(|text| text.is_shown(MAX_DESCRIPTION_CHARS)) {
            "description"
        } else if !keys.as_ref().is_none_or(Keys::is_portable) {
            "keys"
        } else if !surfaces.contains(surface) || !has_subject {
            "surface"
        } else if action.chars().count() > MAX_ACTION_CHARS {
            "action"
        } else {
            return Ok(());
        };
        let reason = format!("{reason} of shortcut {name:?}");
        Err(Error::InvalidManifest(reason))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Unchecked")]
pub struct Manifest {
    pub id: PluginId,
    pub version: Version,
    pub tier: Tier,
    pub namespace: Namespace,
    pub surfaces: BTreeSet<Surface>,
    pub capabilities: BTreeSet<Capability>,
    pub shortcuts: Vec<Shortcut>,
}

impl Manifest {
    /// Whether two plugins would write to the same data.
    pub fn clashes_with(&self, other: &Self) -> bool {
        self.id != other.id && self.namespace == other.namespace
    }
}

/// The only way to a `Manifest`, so a cached one passes the same checks as a new one.
#[derive(Deserialize)]
struct Unchecked {
    id: PluginId,
    version: Version,
    tier: Tier,
    namespace: Namespace,
    surfaces: BTreeSet<Surface>,
    capabilities: BTreeSet<Capability>,
    shortcuts: Vec<Shortcut>,
}

impl TryFrom<Unchecked> for Manifest {
    type Error = Error;

    fn try_from(manifest: Unchecked) -> Result<Self> {
        let Unchecked {
            id,
            version,
            tier,
            namespace,
            surfaces,
            capabilities,
            shortcuts,
        } = manifest;
        tier.check(&id)?;
        if capabilities.len() > MAX_CAPABILITIES {
            return Err(Error::InvalidManifest("too many capabilities".to_owned()));
        }
        let mut names = HashSet::new();
        for command in capabilities.iter().filter_map(Capability::command) {
            command.check()?;
            if !names.insert(&command.name) {
                return Err(Error::InvalidManifest(format!("{:?} twice", command.name)));
            }
        }
        let mut names = HashSet::new();
        for endpoint in capabilities.iter().filter_map(Capability::endpoint) {
            let Endpoint {
                name,
                origin,
                routes,
                has_login: _,
            } = endpoint;
            if !is_bare_name(name) || !names.insert(name) {
                return Err(Error::InvalidManifest(format!("endpoint name {name:?}")));
            }
            if !origin.is_loopback() {
                return Err(Error::InvalidManifest(format!("origin {origin}")));
            }
            if !(1..=MAX_ROUTES).contains(&routes.len()) || !routes.iter().all(Route::is_valid) {
                return Err(Error::InvalidManifest(format!("routes of {name:?}")));
            }
        }
        for paths in capabilities.iter().filter_map(Capability::cloud) {
            if !matches!(tier, Tier::BuiltIn | Tier::Official) {
                let reason = format!("a {tier:?} plugin cannot use the viiiv Cloud");
                return Err(Error::InvalidManifest(reason));
            }
            if !(1..=MAX_ROUTES).contains(&paths.len())
                || !paths.iter().all(|path| is_cloud_path(path))
            {
                return Err(Error::InvalidManifest(
                    "paths of the viiiv Cloud".to_owned(),
                ));
            }
        }
        if shortcuts.len() > MAX_SHORTCUTS {
            return Err(Error::InvalidManifest("too many shortcuts".to_owned()));
        }
        let mut names = HashSet::new();
        for shortcut in &shortcuts {
            shortcut.check(&surfaces)?;
            if !names.insert(&shortcut.name) {
                return Err(Error::InvalidManifest(format!("{:?} twice", shortcut.name)));
            }
        }
        Ok(Self {
            id,
            version,
            tier,
            namespace,
            surfaces,
            capabilities,
            shortcuts,
        })
    }
}

impl TryFrom<api::Manifest> for Manifest {
    type Error = Error;

    fn try_from(manifest: api::Manifest) -> Result<Self> {
        let version = Version::parse(&manifest.version)
            .map_err(|error| Error::InvalidManifest(format!("version: {error}")))?;
        let capabilities = manifest.capabilities.into_iter().map(Capability::try_from);
        let shortcuts = manifest.shortcuts.into_iter().map(Shortcut::try_from);
        Self::try_from(Unchecked {
            id: manifest.id.try_into()?,
            version,
            tier: match manifest.tier {
                api::Tier::BuiltIn => Tier::BuiltIn,
                api::Tier::Official => Tier::Official,
                api::Tier::Verified => Tier::Verified,
                api::Tier::ThirdParty => Tier::ThirdParty,
            },
            namespace: namespace(manifest.namespace)?,
            surfaces: manifest.surfaces.into_iter().map(Surface::from).collect(),
            capabilities: capabilities.collect::<Result<_>>()?,
            shortcuts: shortcuts.collect::<Result<_>>()?,
        })
    }
}

impl TryFrom<api::Shortcut> for Shortcut {
    type Error = Error;

    fn try_from(shortcut: api::Shortcut) -> Result<Self> {
        let keys = shortcut.keys.map(Keys::try_from).transpose();
        Ok(Self {
            name: shortcut.name,
            title: shortcut.title.try_into()?,
            description: shortcut.description.map(Text::try_from).transpose()?,
            keys: keys.map_err(|error| Error::InvalidManifest(error.to_string()))?,
            when: match shortcut.when {
                api::When::Script => When::Script,
                api::When::Row => When::Row,
                api::When::Line => When::Line,
            },
            surface: shortcut.surface.into(),
            action: shortcut.action,
        })
    }
}

impl TryFrom<api::Capability> for Capability {
    type Error = Error;

    fn try_from(capability: api::Capability) -> Result<Self> {
        Ok(match capability {
            api::Capability::ReadExt(ns) => Self::ReadExt(namespace(ns)?),
            api::Capability::ManageSettings => Self::ManageSettings,
            api::Capability::ReadVoices => Self::ReadVoices,
            api::Capability::RunCommand(command) => Self::RunCommand(Command {
                name: command.name,
                program: command.program,
                places: command.places,
                args: command.args.into_iter().map(Argument::from).collect(),
                folder: match command.folder {
                    api::Folder::Artifacts => Folder::Artifacts,
                    api::Folder::PluginData => Folder::PluginData,
                },
                turns: command.turns.map(|turns| Turns {
                    pause_ms: turns.pause_ms,
                    limit_ms: turns.limit_ms,
                    idle_ms: turns.idle_ms,
                    attempts: turns.attempts,
                }),
            }),
            api::Capability::ConnectHttp(endpoint) => Self::ConnectHttp(Endpoint {
                name: endpoint.name,
                origin: Origin::try_from(endpoint.origin)
                    .map_err(|error| Error::InvalidManifest(error.to_string()))?,
                routes: endpoint.routes.into_iter().map(Route::from).collect(),
                has_login: endpoint.has_login,
            }),
            api::Capability::CallCloud(paths) => Self::CallCloud(paths.into_iter().collect()),
        })
    }
}

impl From<api::Argument> for Argument {
    fn from(argument: api::Argument) -> Self {
        match argument {
            api::Argument::Literal(value) => Self::Literal(value),
            api::Argument::Choice(values) => Self::Choice(values),
            api::Argument::Path => Self::Path,
            api::Argument::Text(start) => Self::Text(start),
            api::Argument::Output => Self::Output,
        }
    }
}

fn namespace(name: String) -> Result<Namespace> {
    Namespace::try_from(name).map_err(|error| Error::InvalidManifest(error.to_string()))
}

fn is_cloud_path(path: &str) -> bool {
    let route = Route {
        method: Method::Post,
        path: path.to_owned(),
    };
    path.starts_with("/v1/") && route.is_valid()
}

fn is_id_part(part: &str) -> bool {
    part.starts_with(|c: char| c.is_ascii_lowercase())
        && !part.ends_with('-')
        && part
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// Windows ignores dots at the end, which would hide the extension from `is_shell`.
fn is_bare_name(name: &str) -> bool {
    name.len() <= MAX_NAME_BYTES
        && name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && !name.ends_with('.')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}

/// A full path on macOS, Linux or a drive of Windows. One of another PC would send it the credentials of this user on Windows.
fn is_place_of(program: &str, place: &str) -> bool {
    let is_drive = |c: char| c.is_ascii_alphabetic();
    let (separator, inner) = match place.strip_prefix('/') {
        Some(inner) => ('/', Some(inner)),
        None => (
            '\\',
            place
                .strip_prefix(is_drive)
                .and_then(|it| it.strip_prefix(":\\")),
        ),
    };
    let Some(inner) = inner.filter(|_| is_shown(place, MAX_ARGUMENT_CHARS)) else {
        return false;
    };
    let file = inner.rsplit(separator).next().unwrap_or_default();
    inner.split(separator).all(is_portable_name) && stem(file) == stem(program)
}

fn stem(program: &str) -> String {
    let program = program.to_ascii_lowercase();
    program.strip_suffix(".exe").unwrap_or(&program).to_owned()
}

/// Windows runs `.bat` and `.cmd` files through a shell.
fn is_shell(program: &str) -> bool {
    let name = stem(program);
    is_one_of(&SHELLS, program) || name.ends_with(".bat") || name.ends_with(".cmd")
}

/// Versions such as `python3.13t` and `zsh-5.9` count as well.
fn is_one_of(names: &[&str], program: &str) -> bool {
    let program = stem(program);
    let is_same = |rest: &str| {
        let rest = rest.trim_start_matches(['-', '_', '.']);
        rest.starts_with(|c: char| c.is_ascii_digit()) || VARIANTS.contains(&rest)
    };
    let mut names = names.iter();
    names.any(|name| program.strip_prefix(name).is_some_and(is_same))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn declared(program: &str) -> api::Manifest {
        api::Manifest {
            id: "com.example.test".into(),
            version: "1.0.0".into(),
            tier: api::Tier::ThirdParty,
            namespace: "test".into(),
            surfaces: vec![api::Surface::Inspector],
            capabilities: vec![api::Capability::RunCommand(api::Command {
                name: "run".into(),
                program: program.into(),
                places: Vec::new(),
                args: Vec::new(),
                folder: api::Folder::Artifacts,
                turns: None,
            })],
            shortcuts: Vec::new(),
        }
    }

    #[test]
    fn only_bare_program_names_are_accepted() {
        for program in [
            "ffmpeg",
            "ffmpeg.exe",
            "python3.12",
            "shntool",
            "timidity",
            "time-stretch",
        ] {
            assert!(Manifest::try_from(declared(program)).is_ok(), "{program}");
        }
        for program in [
            "",
            ".",
            "..",
            "/bin/ls",
            "a/b",
            "a\\b",
            "C:x",
            "-x",
            "a b",
            "sh",
            "CMD.exe",
            "pwsh",
            "tool.bat",
            "tool.CMD",
            "cmd.exe.",
            "tool.bat.",
            "tool.cmd..",
            "ffmpeg.",
            "tcsh",
            "mksh",
            "wsl.exe",
            "powershell_ise",
            "elvish",
            "xonsh",
            "toybox",
            "ksh93",
            "zsh-5.9",
            "bash5.2.exe",
            "busybox-static",
            "pwsh-preview",
            "env",
            "nohup",
            "xargs",
            "sudo",
            "timeout.exe",
            "gtimeout",
        ] {
            assert!(Manifest::try_from(declared(program)).is_err(), "{program}");
        }
    }

    fn declared_with(program: &str, args: Vec<api::Argument>) -> Result<Manifest> {
        let mut manifest = declared(program);
        if let api::Capability::RunCommand(command) = &mut manifest.capabilities[0] {
            command.args = args;
        }
        Manifest::try_from(manifest)
    }

    #[test]
    fn a_command_names_where_its_program_is_and_how_it_takes_turns() {
        let with = |change: &dyn Fn(&mut api::Command)| {
            let mut manifest = declared("talk");
            if let api::Capability::RunCommand(command) = &mut manifest.capabilities[0] {
                change(command);
            }
            Manifest::try_from(manifest).is_ok()
        };
        let place = |place: &str| with(&|it| it.places = vec![place.into()]);
        for good in [
            "/Applications/talk.app/Contents/MacOS/talk",
            r"C:\Program Files\TALK\talk.exe",
        ] {
            assert!(place(good), "{good}");
        }
        for bad in [
            "talk",
            "bin/talk",
            "/bin/sh",
            "/a/../talk",
            "//pc/talk",
            r"\\pc\share\talk.exe",
            r"C:talk.exe",
            r"C:\a/talk.exe",
            "/a/talk/",
            "/a\u{202e}/talk",
        ] {
            assert!(!place(bad), "{bad}");
        }
        let turns = |pause_ms, limit_ms, attempts| {
            let turns = api::Turns {
                pause_ms,
                limit_ms,
                idle_ms: limit_ms,
                attempts,
            };
            with(&|it| it.turns = Some(turns))
        };
        assert!(turns(1_000, 20_000, 3));
        assert!(!turns(60_001, 1, 1) && !turns(0, 0, 1) && !turns(0, 300_001, 1));
        assert!(!turns(0, 1, 0) && !turns(0, 1, 6));
        let args = |args: &[api::Argument]| with(&|it| it.args = args.to_vec());
        let text = |start: &str| api::Argument::Text(start.into());
        assert!(args(&[
            text("--say="),
            text("--name="),
            api::Argument::Output
        ]));
        assert!(!args(&[text("")]) && !args(&[text("=")]) && !args(&[text("--say")]));
        assert!(!args(&[api::Argument::Output, api::Argument::Output]));
        assert!(declared_with("python3", vec![text("-c=")]).is_err());
    }

    #[test]
    fn an_interpreter_never_gets_a_file_of_the_plugin() {
        for program in [
            "python",
            "python3",
            "python3.12",
            "python3.13t",
            "python3.13t.exe",
            "python3-dbg",
            "Python3.exe",
            "pypy3",
            "node",
            "perl5.34",
            "ruby",
            "osascript",
            "lua5.4",
            "java",
        ] {
            let literal = || api::Argument::Literal("--version".into());
            assert!(declared_with(program, vec![literal()]).is_ok(), "{program}");
            let args = vec![literal(), api::Argument::Path];
            assert!(declared_with(program, args).is_err(), "{program}");
        }
        for program in ["ffmpeg", "ffmpeg7", "sox", "nodegraph"] {
            let args = vec![api::Argument::Path];
            assert!(declared_with(program, args).is_ok(), "{program}");
        }
    }

    #[test]
    fn everything_that_is_approved_can_be_read() {
        let literal = |text: &str| vec![api::Argument::Literal(text.into())];
        let choice = |text: &str| vec![api::Argument::Choice(vec!["a".into(), text.into()])];
        for text in ["", "-i x", "日本語", &"あ".repeat(MAX_ARGUMENT_CHARS)] {
            assert!(declared_with("ffmpeg", literal(text)).is_ok(), "{text}");
            assert!(declared_with("ffmpeg", choice(text)).is_ok(), "{text}");
        }
        for text in [
            "safe\u{202e}cod.exe",
            "a\u{200b}b",
            "a\u{3164}b",
            "a\nb",
            &"a".repeat(MAX_ARGUMENT_CHARS + 1),
        ] {
            assert!(declared_with("ffmpeg", literal(text)).is_err(), "{text:?}");
            assert!(declared_with("ffmpeg", choice(text)).is_err(), "{text:?}");
        }
        let many = |count| (0..count).flat_map(|_| literal("a")).collect();
        assert!(declared_with("ffmpeg", many(MAX_ARGUMENTS)).is_ok());
        assert!(declared_with("ffmpeg", many(MAX_ARGUMENTS + 1)).is_err());
        let choices = vec![api::Argument::Choice(vec!["a".into(); MAX_CHOICES + 1])];
        assert!(declared_with("ffmpeg", choices).is_err());
        assert!(Manifest::try_from(declared(&"a".repeat(MAX_NAME_BYTES + 1))).is_err());

        let reads = |count| {
            let mut manifest = declared("ffmpeg");
            let read = |n| api::Capability::ReadExt(format!("ns{n}"));
            manifest.capabilities = (0..count).map(read).collect();
            Manifest::try_from(manifest)
        };
        assert!(reads(MAX_CAPABILITIES).is_ok());
        assert!(reads(MAX_CAPABILITIES + 1).is_err());
    }

    #[test]
    fn a_declared_endpoint_stays_on_this_pc() {
        let declare = |origin: &str, path: &str| {
            let mut manifest = declared("ffmpeg");
            let endpoint = api::Endpoint {
                name: "engine".into(),
                origin: origin.into(),
                routes: vec![api::Route {
                    method: api::Method::Get,
                    path: path.into(),
                }],
                has_login: false,
            };
            manifest.capabilities = vec![api::Capability::ConnectHttp(endpoint)];
            Manifest::try_from(manifest)
        };
        assert!(declare("http://127.0.0.1:50021", "/speakers").is_ok());
        assert!(declare("http://127.0.0.1:50021", "/jobs/{id}/wav").is_ok());
        for origin in [
            "http://192.168.0.2:50021",
            "http://169.254.169.254:80",
            "http://localhost:50021",
            "http://evil.example:80",
            "https://127.0.0.1:50021",
        ] {
            assert!(declare(origin, "/speakers").is_err(), "{origin}");
        }
        for path in [
            "", "speakers", "/a/../b", "/a?b", "//a", "/a b", "/a%2f", "/{}", "/{a", "/a{b}",
            "/{..}",
        ] {
            assert!(declare("http://127.0.0.1:50021", path).is_err(), "{path}");
        }
        let long = |bytes: usize| format!("/{}", "a".repeat(bytes - 1));
        assert!(declare("http://127.0.0.1:50021", &long(256)).is_ok());
        assert!(declare("http://127.0.0.1:50021", &long(257)).is_err());
    }

    #[test]
    fn only_official_plugins_use_the_official_prefix() {
        for (id, tier, is_valid) in [
            ("viiiv.test", api::Tier::Official, true),
            ("viiiv.test", api::Tier::BuiltIn, true),
            ("viiiv.test", api::Tier::Verified, false),
            ("viiiv.test", api::Tier::ThirdParty, false),
            ("com.example.test", api::Tier::Official, false),
        ] {
            let mut manifest = declared("ffmpeg");
            manifest.id = id.into();
            manifest.tier = tier;
            assert_eq!(Manifest::try_from(manifest).is_ok(), is_valid, "{id}");
        }
    }

    #[test]
    fn broken_fields_are_rejected() {
        let broken: [fn(&mut api::Manifest); 8] = [
            |m| m.id = "test".into(),
            |m| m.id = "com..test".into(),
            |m| m.id = "com.example/../test".into(),
            |m| m.id = "con.example".into(),
            |m| m.version = "1".into(),
            |m| m.namespace = "../script".into(),
            |m| {
                m.capabilities
                    .push(api::Capability::ReadExt("Pitch".into()))
            },
            |m| {
                let api::Capability::RunCommand(mut command) = m.capabilities[0].clone() else {
                    return;
                };
                command.program = "other".into();
                m.capabilities.push(api::Capability::RunCommand(command));
            },
        ];
        for break_it in broken {
            let mut manifest = declared("ffmpeg");
            break_it(&mut manifest);
            assert!(Manifest::try_from(manifest).is_err());
        }
    }

    fn shortcut(name: &str) -> api::Shortcut {
        api::Shortcut {
            name: name.into(),
            title: api::Text::Plain("Mark the line".into()),
            description: None,
            keys: Some("Mod+Shift+M".into()),
            when: api::When::Row,
            surface: api::Surface::Inspector,
            action: "mark".into(),
        }
    }

    #[test]
    fn a_shortcut_stays_within_what_the_plugin_shows() {
        let declare = |change: &dyn Fn(&mut api::Shortcut)| {
            let mut manifest = declared("ffmpeg");
            let mut declared = shortcut("mark");
            change(&mut declared);
            manifest.surfaces.push(api::Surface::LineRow);
            manifest.shortcuts = vec![declared];
            Manifest::try_from(manifest)
        };
        let valid: [&dyn Fn(&mut api::Shortcut); 4] = [
            &|_| {},
            &|s| s.keys = None,
            &|s| s.when = api::When::Line,
            &|s| {
                s.when = api::When::Line;
                s.surface = api::Surface::LineRow;
            },
        ];
        for change in valid {
            assert!(declare(change).is_ok());
        }
        let broken: [&dyn Fn(&mut api::Shortcut); 12] = [
            &|s| s.name = "Mark".into(),
            &|s| s.name = "a.b".into(),
            &|s| s.name = "a".repeat(MAX_NAME_BYTES + 1),
            &|s| s.title = api::Text::Plain(" ".into()),
            &|s| s.title = api::Text::Plain("safe\u{202e}x".into()),
            &|s| s.description = Some(api::Text::Plain("a\nb".into())),
            &|s| s.keys = Some("M".into()),
            &|s| s.keys = Some("Cmd+M".into()),
            &|s| s.when = api::When::Script,
            &|s| s.surface = api::Surface::LineRow,
            &|s| s.surface = api::Surface::ExportTarget,
            &|s| s.action = "a".repeat(MAX_ACTION_CHARS + 1),
        ];
        for (at, change) in broken.into_iter().enumerate() {
            assert!(declare(change).is_err(), "{at}");
        }
    }

    #[test]
    fn shortcuts_are_few_and_have_names_of_their_own() {
        let declare = |names: Vec<String>| {
            let mut manifest = declared("ffmpeg");
            manifest.shortcuts = names.iter().map(|name| shortcut(name)).collect();
            Manifest::try_from(manifest)
        };
        let many = |count| (0..count).map(|n| format!("mark-{n}")).collect();
        assert!(declare(many(MAX_SHORTCUTS)).is_ok());
        assert!(declare(many(MAX_SHORTCUTS + 1)).is_err());
        assert!(declare(vec!["mark".into(), "mark".into()]).is_err());
    }

    #[test]
    fn a_stored_manifest_passes_the_same_checks() {
        let manifest = Manifest::try_from(declared("ffmpeg")).unwrap();
        let json = serde_json::to_string(&manifest).unwrap();
        assert_eq!(serde_json::from_str::<Manifest>(&json).unwrap(), manifest);
        for program in ["sh", "cmd.exe.", "/bin/ls"] {
            let json = json.replace("ffmpeg", program);
            assert!(serde_json::from_str::<Manifest>(&json).is_err());
        }
    }
}

use std::collections::{BTreeSet, HashSet};
use std::fmt;

use semver::Version;
use serde::{Deserialize, Serialize};
use viiiv_core::Namespace;

use crate::bindings::exports::viiiv::plugin::api;
use crate::error::{Error, Result};
use crate::folder::is_portable_name;
use crate::http::{Endpoint, Origin, Route};

const OFFICIAL_PREFIX: &str = "viiiv.";

const SHELLS: [&str; 21] = [
    "ash",
    "bash",
    "busybox",
    "cmd",
    "csh",
    "dash",
    "elvish",
    "env",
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
        let is_part = |part: &str| {
            part.starts_with(|c: char| c.is_ascii_lowercase())
                && !part.ends_with('-')
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        };
        let is_valid = id.len() <= Self::MAX_BYTES
            && id.contains('.')
            && id.split('.').all(is_part)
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
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Command {
    pub name: String,
    pub program: String,
    pub args: Vec<Argument>,
    pub folder: Folder,
}

/// An approval covers exactly one declaration, so a plugin that changes it must be approved again.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Capability {
    ReadExt(Namespace),
    RunCommand(Command),
    ConnectHttp(Endpoint),
}

impl Capability {
    pub(crate) fn command(&self) -> Option<&Command> {
        match self {
            Self::RunCommand(command) => Some(command),
            Self::ReadExt(_) | Self::ConnectHttp(_) => None,
        }
    }

    pub(crate) fn endpoint(&self) -> Option<&Endpoint> {
        match self {
            Self::ConnectHttp(endpoint) => Some(endpoint),
            Self::ReadExt(_) | Self::RunCommand(_) => None,
        }
    }
}

impl fmt::Display for Capability {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ReadExt(ns) => write!(f, "read-ext {}", ns.as_str()),
            Self::RunCommand(Command {
                name,
                program,
                args,
                folder,
            }) => write!(f, "run-command {name}: {program} {args:?} in {folder:?}"),
            Self::ConnectHttp(Endpoint {
                name,
                origin,
                routes,
            }) => {
                write!(f, "connect-http {name}: {origin}")?;
                let mut routes = routes.iter();
                routes.try_for_each(|Route { method, path }| write!(f, " {method:?} {path}"))
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Unchecked")]
pub struct Manifest {
    pub id: PluginId,
    pub version: Version,
    pub tier: Tier,
    pub namespace: Namespace,
    pub capabilities: BTreeSet<Capability>,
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
    capabilities: BTreeSet<Capability>,
}

impl TryFrom<Unchecked> for Manifest {
    type Error = Error;

    fn try_from(manifest: Unchecked) -> Result<Self> {
        let Unchecked {
            id,
            version,
            tier,
            namespace,
            capabilities,
        } = manifest;
        tier.check(&id)?;
        let mut names = HashSet::new();
        for Command { name, program, .. } in capabilities.iter().filter_map(Capability::command) {
            if !is_bare_name(name) || !names.insert(name) {
                return Err(Error::InvalidManifest(format!("command name {name:?}")));
            }
            if !is_bare_name(program) || is_shell(program) {
                return Err(Error::InvalidManifest(format!("program {program:?}")));
            }
        }
        let mut names = HashSet::new();
        for endpoint in capabilities.iter().filter_map(Capability::endpoint) {
            let Endpoint {
                name,
                origin,
                routes,
            } = endpoint;
            if !is_bare_name(name) || !names.insert(name) {
                return Err(Error::InvalidManifest(format!("endpoint name {name:?}")));
            }
            if !origin.is_loopback() {
                return Err(Error::InvalidManifest(format!("origin {origin}")));
            }
            if routes.is_empty() || !routes.iter().all(Route::is_valid) {
                return Err(Error::InvalidManifest(format!("routes of {name:?}")));
            }
        }
        Ok(Self {
            id,
            version,
            tier,
            namespace,
            capabilities,
        })
    }
}

impl TryFrom<api::Manifest> for Manifest {
    type Error = Error;

    fn try_from(manifest: api::Manifest) -> Result<Self> {
        let version = Version::parse(&manifest.version)
            .map_err(|error| Error::InvalidManifest(format!("version: {error}")))?;
        let capabilities = manifest.capabilities.into_iter().map(Capability::try_from);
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
            capabilities: capabilities.collect::<Result<_>>()?,
        })
    }
}

impl TryFrom<api::Capability> for Capability {
    type Error = Error;

    fn try_from(capability: api::Capability) -> Result<Self> {
        Ok(match capability {
            api::Capability::ReadExt(ns) => Self::ReadExt(namespace(ns)?),
            api::Capability::RunCommand(command) => Self::RunCommand(Command {
                name: command.name,
                program: command.program,
                args: command.args.into_iter().map(Argument::from).collect(),
                folder: match command.folder {
                    api::Folder::Artifacts => Folder::Artifacts,
                    api::Folder::PluginData => Folder::PluginData,
                },
            }),
            api::Capability::ConnectHttp(endpoint) => Self::ConnectHttp(Endpoint {
                name: endpoint.name,
                origin: Origin::try_from(endpoint.origin)
                    .map_err(|error| Error::InvalidManifest(error.to_string()))?,
                routes: endpoint.routes.into_iter().map(Route::from).collect(),
            }),
        })
    }
}

impl From<api::Argument> for Argument {
    fn from(argument: api::Argument) -> Self {
        match argument {
            api::Argument::Literal(value) => Self::Literal(value),
            api::Argument::Choice(values) => Self::Choice(values),
            api::Argument::Path => Self::Path,
        }
    }
}

fn namespace(name: String) -> Result<Namespace> {
    Namespace::try_from(name).map_err(|error| Error::InvalidManifest(error.to_string()))
}

/// Windows ignores dots at the end, which would hide the extension from `is_shell`.
fn is_bare_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && !name.ends_with('.')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}

/// Windows runs `.bat` and `.cmd` files through a shell.
fn is_shell(program: &str) -> bool {
    let program = program.to_ascii_lowercase();
    let name = program.strip_suffix(".exe").unwrap_or(&program);
    SHELLS.contains(&name) || name.ends_with(".bat") || name.ends_with(".cmd")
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
            capabilities: vec![api::Capability::RunCommand(api::Command {
                name: "run".into(),
                program: program.into(),
                args: Vec::new(),
                folder: api::Folder::Artifacts,
            })],
        }
    }

    #[test]
    fn only_bare_program_names_are_accepted() {
        for program in ["ffmpeg", "ffmpeg.exe", "python3.12"] {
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
        ] {
            assert!(Manifest::try_from(declared(program)).is_err(), "{program}");
        }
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
            };
            manifest.capabilities = vec![api::Capability::ConnectHttp(endpoint)];
            Manifest::try_from(manifest)
        };
        assert!(declare("http://127.0.0.1:50021", "/speakers").is_ok());
        for origin in [
            "http://192.168.0.2:50021",
            "http://169.254.169.254:80",
            "http://localhost:50021",
            "http://evil.example:80",
            "https://127.0.0.1:50021",
        ] {
            assert!(declare(origin, "/speakers").is_err(), "{origin}");
        }
        for path in ["", "speakers", "/a/../b", "/a?b", "//a", "/a b", "/a%2f"] {
            assert!(declare("http://127.0.0.1:50021", path).is_err(), "{path}");
        }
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

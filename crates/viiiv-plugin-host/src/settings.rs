use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::{Error, Result};
use crate::folder::{is_portable_name, replace_private};
use crate::http::{Endpoint, Login, Origin};
use crate::manifest::{Capability, Command, Manifest, PluginId, Tier};
use crate::text::Text;
use crate::texts;

const SCOPE_BYTES: usize = 8;

/// What a loaded plugin may use. The default is nothing.
#[derive(Clone, Debug, Default)]
pub struct Grant {
    pub approved: BTreeSet<Capability>,
    /// Servers that a person chose instead of the declared ones, by endpoint name.
    pub origins: BTreeMap<String, Origin>,
    pub logins: BTreeMap<String, ServerLogin>,
    /// Programs that a person chose instead of the declared ones, by name.
    pub programs: BTreeMap<String, ProgramPath>,
}

/// The full path of a program on this PC.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ProgramPath(String);

impl ProgramPath {
    pub fn path(&self) -> &Path {
        Path::new(&self.0)
    }

    /// The program that `input` names, which has to be one that all of `commands` may run.
    fn find(input: &str, name: &str, commands: &[&Command]) -> Result<Self> {
        let mut found = Self::try_from(input.trim().to_owned()).map_err(Error::Denied)?;
        // macOS shows an app as one file, but the program is in it.
        if found.path().extension().is_some_and(|it| it == "app") {
            let inner = found.path().join("Contents/MacOS").join(name);
            found = Self(inner.display().to_string());
        }
        let path = found.path();
        if !path.is_file() {
            return Err(Error::Denied(texts::not_a_program_path()));
        }
        // A link can have another name than what it leads to.
        for path in [path, &path.canonicalize()?] {
            let file = path.file_name().unwrap_or_default().to_string_lossy();
            if !commands.iter().all(|command| command.may_be(&file)) {
                return Err(Error::Denied(texts::program_refused()));
            }
        }
        Ok(found)
    }
}

impl TryFrom<String> for ProgramPath {
    type Error = Text;

    fn try_from(text: String) -> std::result::Result<Self, Text> {
        let path = Path::new(&text);
        // Even looking at a path of another PC would send it the credentials of this user on Windows.
        // Windows takes both separators, also mixed.
        let is_remote = text.replace('/', r"\").starts_with(r"\\");
        let file = path.file_name().and_then(|name| name.to_str());
        if path.is_absolute() && !is_remote && file.is_some_and(is_portable_name) {
            Ok(Self(text))
        } else {
            Err(texts::not_a_program_path())
        }
    }
}

impl From<ProgramPath> for String {
    fn from(path: ProgramPath) -> Self {
        path.0
    }
}

/// A login is for one server only, so that no other one is ever told of it.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ServerLogin {
    pub origin: Origin,
    pub login: Login,
}

impl Grant {
    pub fn login(&self, endpoint: &str, origin: &Origin) -> Option<&Login> {
        let kept = self.logins.get(endpoint)?;
        (kept.origin == *origin).then_some(&kept.login)
    }

    /// Names the servers and programs in use, or nothing while all are the declared ones.
    pub(crate) fn scope(&self, manifest: &Manifest) -> Option<String> {
        let mut hasher = Sha256::new();
        let mut is_changed = false;
        for Endpoint { name, origin, .. } in manifest
            .capabilities
            .iter()
            .filter_map(Capability::endpoint)
        {
            let chosen = self.origins.get(name).filter(|chosen| *chosen != origin);
            if let Some(chosen) = chosen {
                is_changed = true;
                hasher.update(format!("{name} {chosen}\n"));
            }
        }
        for (name, chosen) in &self.programs {
            is_changed = true;
            hasher.update(format!("{name} {}\n", chosen.0));
        }
        let hash = hasher.finalize();
        let hash = hash.iter().take(SCOPE_BYTES);
        is_changed.then(|| hash.map(|byte| format!("{byte:02x}")).collect())
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct Choice {
    /// A plugin from another source inherits nothing.
    tier: Tier,
    #[serde(default = "enabled")]
    is_enabled: bool,
    approved: BTreeSet<Capability>,
    origins: BTreeMap<String, Origin>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    logins: BTreeMap<String, ServerLogin>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    programs: BTreeMap<String, ProgramPath>,
}

fn enabled() -> bool {
    true
}

impl Choice {
    /// What of `capabilities` is no more than the person has allowed.
    fn allowed(&self, capabilities: &BTreeSet<Capability>) -> BTreeSet<Capability> {
        let is_allowed = |new: &&Capability| self.approved.iter().any(|old| old.covers(new));
        capabilities.iter().filter(is_allowed).cloned().collect()
    }

    fn origin(&self, manifest: &Manifest, endpoint: &str) -> Option<Origin> {
        let declared = declared(manifest, endpoint)?;
        Some(
            self.origins
                .get(endpoint)
                .unwrap_or(&declared.origin)
                .clone(),
        )
    }
}

fn declared<'a>(manifest: &'a Manifest, endpoint: &str) -> Option<&'a Endpoint> {
    let mut declared = manifest
        .capabilities
        .iter()
        .filter_map(Capability::endpoint);
    declared.find(|it| it.name == endpoint)
}

/// What a person decided about plugins on this PC. The file must be out of reach of plugins and jobs.
#[derive(Clone)]
pub struct Settings {
    path: PathBuf,
    choices: BTreeMap<PluginId, Choice>,
}

impl Settings {
    /// A damaged file counts as no decisions, so everything is asked again.
    pub fn open(path: PathBuf) -> io::Result<Self> {
        let choices = match fs::read(&path) {
            Ok(json) => serde_json::from_slice(&json).unwrap_or_default(),
            Err(error) if error.kind() == io::ErrorKind::NotFound => BTreeMap::new(),
            Err(error) => return Err(error),
        };
        Ok(Self { path, choices })
    }

    pub fn is_enabled(&self, manifest: &Manifest) -> bool {
        let choice = self.choice(manifest);
        choice.map_or(manifest.tier == Tier::BuiltIn, |choice| choice.is_enabled)
    }

    /// The other decisions stay, so that a plugin can be stopped for a while.
    pub fn set_enabled(&mut self, manifest: &Manifest, is_enabled: bool) -> Result<()> {
        self.change(manifest, |choice| choice.is_enabled = is_enabled)
    }

    /// Takes the decisions over to another version. What it asks for beyond them has to be approved.
    pub fn carry_over(&mut self, manifest: &Manifest) -> Result<()> {
        if self.choice(manifest).is_none() {
            return Ok(());
        }
        self.change(manifest, |_| {})
    }

    /// Goes back to the decisions of an earlier clone.
    pub fn restore(&mut self, earlier: Self) -> Result<()> {
        self.save(earlier.choices)
    }

    /// Forgets every decision about the plugin.
    pub fn forget(&mut self, id: &PluginId) -> Result<()> {
        if !self.choices.contains_key(id) {
            return Ok(());
        }
        let mut choices = self.choices.clone();
        choices.remove(id);
        self.save(choices)
    }

    /// `shown` is what the person saw when approving.
    pub fn approve(&mut self, manifest: &Manifest, shown: &BTreeSet<Capability>) -> Result<()> {
        self.change(manifest, |choice| {
            choice.approved.extend(&manifest.capabilities & shown);
        })
    }

    pub fn revoke(&mut self, manifest: &Manifest) -> Result<()> {
        if self.choice(manifest).is_none() {
            return Ok(());
        }
        self.change(manifest, |choice| choice.approved.clear())
    }

    /// The login for the server that is in use now, which it does not outlive. None forgets it.
    pub fn set_login(
        &mut self,
        manifest: &Manifest,
        endpoint: &str,
        login: Option<Login>,
    ) -> Result<()> {
        if !self.can_reach(manifest, endpoint)?.has_login {
            return Err(Error::Denied(texts::no_login(endpoint)));
        }
        if login.as_ref().is_some_and(|login| !login.is_valid()) {
            return Err(Error::Denied(texts::invalid_login()));
        }
        self.change(manifest, |choice| {
            let kept = login.zip(choice.origin(manifest, endpoint));
            match kept.map(|(login, origin)| ServerLogin { origin, login }) {
                Some(kept) => choice.logins.insert(endpoint.to_owned(), kept),
                None => choice.logins.remove(endpoint),
            };
        })
    }

    fn can_reach<'a>(&self, manifest: &'a Manifest, endpoint: &str) -> Result<&'a Endpoint> {
        let declared = declared(manifest, endpoint);
        let declared = declared.ok_or_else(|| Error::Denied(texts::no_endpoint(endpoint)))?;
        if !self.is_enabled(manifest) {
            return Err(Error::Denied(texts::not_enabled(manifest.id.as_str())));
        }
        Ok(declared)
    }

    /// No origin goes back to the declared one.
    pub fn set_origin(
        &mut self,
        manifest: &Manifest,
        endpoint: &str,
        origin: Option<Origin>,
    ) -> Result<()> {
        self.can_reach(manifest, endpoint)?;
        self.change(manifest, |choice| {
            match origin {
                Some(origin) => choice.origins.insert(endpoint.to_owned(), origin),
                None => choice.origins.remove(endpoint),
            };
        })
    }

    /// No path goes back to the declared program.
    pub fn set_program(
        &mut self,
        manifest: &Manifest,
        program: &str,
        path: Option<&str>,
    ) -> Result<()> {
        let commands = manifest.capabilities.iter().filter_map(Capability::command);
        let commands: Vec<_> = commands.filter(|it| it.program == program).collect();
        if commands.is_empty() {
            return Err(Error::Denied(texts::unknown_program(program)));
        }
        if !self.is_enabled(manifest) {
            return Err(Error::Denied(texts::not_enabled(manifest.id.as_str())));
        }
        let path = path.map(|path| ProgramPath::find(path, program, &commands));
        let path = path.transpose()?;
        self.change(manifest, |choice| {
            match path {
                Some(path) => choice.programs.insert(program.to_owned(), path),
                None => choice.programs.remove(program),
            };
        })
    }

    pub fn grant(&self, manifest: &Manifest) -> Grant {
        let choice = self.choice(manifest);
        choice.map_or_else(Grant::default, |choice| Grant {
            approved: choice.allowed(&manifest.capabilities),
            origins: choice.origins.clone(),
            logins: choice.logins.clone(),
            programs: choice.programs.clone(),
        })
    }

    /// The capabilities to ask about.
    pub fn pending(&self, manifest: &Manifest) -> BTreeSet<Capability> {
        &manifest.capabilities - &self.grant(manifest).approved
    }

    fn choice(&self, manifest: &Manifest) -> Option<&Choice> {
        let choice = self.choices.get(&manifest.id);
        choice.filter(|choice| choice.tier == manifest.tier)
    }

    fn change(&mut self, manifest: &Manifest, change: impl FnOnce(&mut Choice)) -> Result<()> {
        let mut choice = self.choice(manifest).cloned().unwrap_or_else(|| Choice {
            tier: manifest.tier,
            is_enabled: true,
            approved: BTreeSet::new(),
            origins: BTreeMap::new(),
            logins: BTreeMap::new(),
            programs: BTreeMap::new(),
        });
        change(&mut choice);
        let mut logins = std::mem::take(&mut choice.logins);
        logins.retain(|name, kept| choice.origin(manifest, name).as_ref() == Some(&kept.origin));
        choice.logins = logins;
        // An approval for an older declaration must not come back with an older version.
        choice.approved = choice.allowed(&manifest.capabilities);
        // A newer version may do with a program what the person has not chosen it for.
        choice.programs.retain(|name, path| {
            let commands = manifest.capabilities.iter().filter_map(Capability::command);
            let mut commands = commands.filter(|it| it.program == *name).peekable();
            let file = path.path().file_name().unwrap_or_default();
            commands.peek().is_some() && commands.all(|it| it.may_be(&file.to_string_lossy()))
        });
        let mut choices = self.choices.clone();
        choices.insert(manifest.id.clone(), choice);
        self.save(choices)
    }

    fn save(&mut self, choices: BTreeMap<PluginId, Choice>) -> Result<()> {
        let json = serde_json::to_vec_pretty(&choices).map_err(io::Error::from)?;
        self.path.parent().map_or(Ok(()), fs::create_dir_all)?;
        replace_private(&self.path, &[&json])?;
        self.choices = choices;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(tier: &str, id: &str, namespaces: &[&str]) -> Manifest {
        let endpoint = r#"{"connect-http":{"name":"engine","origin":"http://127.0.0.1:1","routes":[{"method":"GET","path":"/a"}]}}"#;
        let reads = namespaces
            .iter()
            .map(|ns| format!(r#",{{"read-ext":"{ns}"}}"#));
        let reads: String = reads.collect();
        serde_json::from_str(&format!(
            r#"{{"id":"{id}","version":"1.0.0","tier":"{tier}","namespace":"test","surfaces":[],"capabilities":[{endpoint}{reads}],"shortcuts":[]}}"#
        ))
        .unwrap()
    }

    #[test]
    fn decisions_survive_a_restart_and_only_new_capabilities_are_asked() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("plugins/settings.json");
        let open = || Settings::open(path.clone()).unwrap();
        let old = manifest("official", "viiiv.test", &["pitch"]);
        let mut settings = open();
        assert!(!settings.is_enabled(&old));
        assert_eq!(settings.pending(&old), old.capabilities);
        settings.approve(&old, &old.capabilities).unwrap();
        let origin = Origin::try_from("http://192.168.0.2:50021".to_owned()).unwrap();
        settings
            .set_origin(&old, "engine", Some(origin.clone()))
            .unwrap();
        assert!(settings.set_origin(&old, "other", None).is_err());

        let settings = open();
        assert!(settings.is_enabled(&old));
        assert!(settings.pending(&old).is_empty());
        assert_eq!(settings.grant(&old).origins["engine"], origin);

        let new = manifest("official", "viiiv.test", &["pitch", "speed"]);
        let pending = settings.pending(&new);
        let pending: Vec<_> = pending.iter().map(ToString::to_string).collect();
        assert_eq!(pending, ["read-ext speed"]);

        let mut settings = settings;
        settings.carry_over(&new).unwrap();
        settings
            .carry_over(&manifest("official", "viiiv.test", &[]))
            .unwrap();
        let pending = settings.pending(&old);
        let pending: Vec<_> = pending.iter().map(ToString::to_string).collect();
        assert_eq!(pending, ["read-ext pitch"], "an older version asks again");
    }

    #[test]
    fn only_what_goes_beyond_an_approval_is_asked_again() {
        let dir = tempfile::tempdir().unwrap();
        let mut settings = Settings::open(dir.path().join("settings.json")).unwrap();
        let command = |args: &str| {
            format!(
                r#"{{"run-command":{{"name":"a","program":"ffmpeg","args":[{args}],"folder":"artifacts"}}}}"#
            )
        };
        let http = |port: u16, routes: &str| {
            format!(
                r#"{{"connect-http":{{"name":"a","origin":"http://127.0.0.1:{port}","routes":[{routes}]}}}}"#
            )
        };
        let (a, b) = (
            r#"{"method":"GET","path":"/a"}"#,
            r#"{"method":"GET","path":"/b"}"#,
        );
        let post = r#"{"method":"POST","path":"/a"}"#;
        let asks = |capability: &str| {
            let mut manifest = manifest("official", "viiiv.test", &[]);
            manifest.capabilities = [serde_json::from_str(capability).unwrap()].into();
            manifest
        };
        for (allowed, asked, is_more) in [
            (http(1, &format!("{a},{b}")), http(1, b), false),
            (http(1, a), http(1, &format!("{a},{b}")), true),
            (http(1, a), http(1, post), true),
            (http(1, a), http(2, a), true),
            (
                r#"{"call-cloud":["/a","/b"]}"#.into(),
                r#"{"call-cloud":["/b"]}"#.into(),
                false,
            ),
            (
                r#"{"call-cloud":["/a"]}"#.into(),
                r#"{"call-cloud":["/a","/b"]}"#.into(),
                true,
            ),
            (
                command(r#"{"choice":["x","y"]},"path""#),
                command(r#"{"literal":"x"},"path""#),
                false,
            ),
            (
                command(r#"{"choice":["x"]}"#),
                command(r#"{"choice":["x","y"]}"#),
                true,
            ),
            (command(r#"{"literal":"x"}"#), command(r#""path""#), true),
            (command(r#"{"literal":"x"}"#), command(""), true),
        ] {
            let old = asks(&allowed);
            settings.forget(&old.id).unwrap();
            settings.approve(&old, &old.capabilities).unwrap();
            let new = asks(&asked);
            settings.carry_over(&new).unwrap();
            assert_eq!(!settings.pending(&new).is_empty(), is_more, "{asked}");
            if !is_more {
                assert!(!settings.pending(&old).is_empty(), "the rest is gone");
            }
        }
    }

    #[test]
    fn an_approval_covers_only_what_was_shown() {
        let dir = tempfile::tempdir().unwrap();
        let mut settings = Settings::open(dir.path().join("settings.json")).unwrap();
        let shown = manifest("official", "viiiv.test", &["pitch"]);
        let current = manifest("official", "viiiv.test", &["speed"]);
        settings.approve(&current, &shown.capabilities).unwrap();
        assert_eq!(settings.grant(&current).approved.len(), 1);
        assert_eq!(settings.pending(&current).len(), 1);
    }

    #[test]
    fn only_enabling_and_approving_enable_a_plugin() {
        let dir = tempfile::tempdir().unwrap();
        let mut settings = Settings::open(dir.path().join("settings.json")).unwrap();
        let manifest = manifest("official", "viiiv.test", &[]);
        let origin = Origin::try_from("http://127.0.0.1:2".to_owned()).unwrap();
        settings.revoke(&manifest).unwrap();
        for origin in [None, Some(origin.clone())] {
            assert!(settings.set_origin(&manifest, "engine", origin).is_err());
        }
        assert!(!settings.is_enabled(&manifest));
        settings.set_enabled(&manifest, true).unwrap();
        settings
            .set_origin(&manifest, "engine", Some(origin))
            .unwrap();
        settings.revoke(&manifest).unwrap();
        assert!(settings.is_enabled(&manifest));
    }

    #[test]
    fn each_choice_of_servers_has_its_own_scope() {
        let manifest = manifest("official", "viiiv.test", &[]);
        let scope = |origin: &str| {
            let origin = Origin::try_from(origin.to_owned()).unwrap();
            let grant = Grant {
                origins: BTreeMap::from([("engine".to_owned(), origin)]),
                ..Grant::default()
            };
            grant.scope(&manifest)
        };
        assert_eq!(Grant::default().scope(&manifest), None);
        assert_eq!(scope("http://127.0.0.1:1"), None);
        assert!(scope("http://127.0.0.1:2").is_some());
        assert_ne!(scope("http://127.0.0.1:2"), scope("http://127.0.0.1:3"));
    }

    #[test]
    fn a_plugin_from_another_source_inherits_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let mut settings = Settings::open(dir.path().join("settings.json")).unwrap();
        let verified = manifest("verified", "com.example.test", &[]);
        settings.approve(&verified, &verified.capabilities).unwrap();
        let impostor = manifest("third-party", "com.example.test", &[]);
        assert!(!settings.is_enabled(&impostor));
        assert!(settings.grant(&impostor).approved.is_empty());
    }

    #[test]
    fn a_revoked_or_damaged_decision_is_asked_again() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let mut settings = Settings::open(path.clone()).unwrap();
        let manifest = manifest("official", "viiiv.test", &[]);
        settings.approve(&manifest, &manifest.capabilities).unwrap();
        settings.revoke(&manifest).unwrap();
        assert!(settings.is_enabled(&manifest));
        assert_eq!(settings.pending(&manifest).len(), 1);
        settings.approve(&manifest, &manifest.capabilities).unwrap();
        settings.set_enabled(&manifest, false).unwrap();
        assert!(!settings.is_enabled(&manifest));
        assert!(settings.pending(&manifest).is_empty());
        settings.forget(&manifest.id).unwrap();
        assert!(!settings.is_enabled(&manifest));
        assert_eq!(settings.pending(&manifest).len(), 1);

        settings.approve(&manifest, &manifest.capabilities).unwrap();
        fs::write(&path, "{").unwrap();
        let settings = Settings::open(path).unwrap();
        assert_eq!(settings.pending(&manifest).len(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn a_person_chooses_only_a_program_that_the_plugin_could_have_declared() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let dir = tempfile::tempdir().unwrap();
        let file = |name: &str| {
            let path = dir.path().join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, "x").unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
            path.display().to_string()
        };
        let path = dir.path().join("settings.json");
        let mut settings = Settings::open(path.clone()).unwrap();
        let command = r#"{"run-command":{"name":"a","program":"talk","args":[{"text":"--say="}],"folder":"artifacts"}}"#;
        let mut manifest = manifest("official", "viiiv.test", &[]);
        manifest.capabilities = [serde_json::from_str(command).unwrap()].into();
        let good = file("my talk 2");
        assert!(
            settings
                .set_program(&manifest, "talk", Some(&good))
                .is_err()
        );
        settings.approve(&manifest, &manifest.capabilities).unwrap();
        assert_eq!(settings.grant(&manifest).scope(&manifest), None);

        for remote in ["//pc/talk", r"\\pc/talk", r"/\pc/talk", r"\/pc/talk"] {
            assert!(
                ProgramPath::try_from(remote.to_owned()).is_err(),
                "{remote}"
            );
        }
        symlink("/bin/sh", dir.path().join("link")).unwrap();
        let link = dir.path().join("link").display().to_string();
        let missing = dir.path().join("missing").display().to_string();
        let folder = dir.path().display().to_string();
        let refused = [file("bash"), file("env"), file("python3"), file("a.bat")];
        let others = [link, missing, folder].into_iter().chain(refused);
        for bad in others.chain(["talk", "../talk", "//pc/talk", r"\\pc\talk", ""].map(Into::into))
        {
            assert!(
                settings.set_program(&manifest, "talk", Some(&bad)).is_err(),
                "{bad}"
            );
        }
        assert!(
            settings
                .set_program(&manifest, "other", Some(&good))
                .is_err()
        );

        settings
            .set_program(&manifest, "talk", Some(&good))
            .unwrap();
        let grant = Settings::open(path).unwrap().grant(&manifest);
        assert_eq!(grant.programs["talk"].0, good);
        assert!(grant.scope(&manifest).is_some());
        assert_eq!(settings.pending(&manifest).len(), 0);
        let app = file("Talk.app/Contents/MacOS/talk");
        let shown = app.strip_suffix("/Contents/MacOS/talk");
        settings.set_program(&manifest, "talk", shown).unwrap();
        assert_eq!(settings.grant(&manifest).programs["talk"].0, app);
        settings.set_program(&manifest, "talk", None).unwrap();
        assert!(settings.grant(&manifest).programs.is_empty());
    }

    #[test]
    fn a_login_is_only_for_the_server_that_it_was_given_for() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let mut settings = Settings::open(path.clone()).unwrap();
        let login = |password: &str| Login {
            user: "me".into(),
            password: password.into(),
        };
        let mut manifest = manifest("official", "viiiv.test", &[]);
        settings.approve(&manifest, &manifest.capabilities).unwrap();
        let refused = settings.set_login(&manifest, "engine", Some(login("secret")));
        assert!(refused.is_err(), "the server wants none");

        let declared = manifest.capabilities.pop_first();
        let Some(Capability::ConnectHttp(mut endpoint)) = declared else {
            panic!("{declared:?}");
        };
        endpoint.has_login = true;
        let there = endpoint.origin.clone();
        manifest.capabilities = [Capability::ConnectHttp(endpoint)].into();
        assert_eq!(settings.pending(&manifest).len(), 1, "it is asked for");
        settings.approve(&manifest, &manifest.capabilities).unwrap();
        for bad in [login(""), login("a\nb"), login(&"a".repeat(257))] {
            assert!(settings.set_login(&manifest, "engine", Some(bad)).is_err());
        }
        settings
            .set_login(&manifest, "engine", Some(login("secret")))
            .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }

        let settings_again = Settings::open(path).unwrap();
        let grant = settings_again.grant(&manifest);
        assert!(!format!("{grant:?}").contains("secret"));
        let other = Origin::try_from("http://127.0.0.1:2".to_owned()).unwrap();
        assert_eq!(grant.login("engine", &there), Some(&login("secret")));
        assert_eq!(grant.login("engine", &other), None);

        settings
            .set_origin(&manifest, "engine", Some(other.clone()))
            .unwrap();
        settings.set_origin(&manifest, "engine", None).unwrap();
        let grant = settings.grant(&manifest);
        assert_eq!(grant.login("engine", &there), None, "it does not come back");
    }
}

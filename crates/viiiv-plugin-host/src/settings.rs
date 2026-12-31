use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::{Error, Result};
use crate::folder::replace;
use crate::http::{Endpoint, Origin};
use crate::manifest::{Capability, Manifest, PluginId, Tier};
use crate::texts;

const SCOPE_BYTES: usize = 8;

/// What a loaded plugin may use. The default is nothing.
#[derive(Clone, Debug, Default)]
pub struct Grant {
    pub approved: BTreeSet<Capability>,
    /// Servers that a person chose instead of the declared ones, by endpoint name.
    pub origins: BTreeMap<String, Origin>,
}

impl Grant {
    /// Names the servers in use, or nothing while all are the declared ones.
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

    /// No origin goes back to the declared one.
    pub fn set_origin(
        &mut self,
        manifest: &Manifest,
        endpoint: &str,
        origin: Option<Origin>,
    ) -> Result<()> {
        let mut declared = manifest.capabilities.iter();
        if !declared.any(|c| c.endpoint().is_some_and(|e| e.name == endpoint)) {
            return Err(Error::Denied(texts::no_endpoint(endpoint)));
        }
        if !self.is_enabled(manifest) {
            return Err(Error::Denied(texts::not_enabled(manifest.id.as_str())));
        }
        self.change(manifest, |choice| {
            match origin {
                Some(origin) => choice.origins.insert(endpoint.to_owned(), origin),
                None => choice.origins.remove(endpoint),
            };
        })
    }

    pub fn grant(&self, manifest: &Manifest) -> Grant {
        let choice = self.choice(manifest);
        choice.map_or_else(Grant::default, |choice| Grant {
            approved: choice.allowed(&manifest.capabilities),
            origins: choice.origins.clone(),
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
        });
        change(&mut choice);
        // An approval for an older declaration must not come back with an older version.
        choice.approved = choice.allowed(&manifest.capabilities);
        let mut choices = self.choices.clone();
        choices.insert(manifest.id.clone(), choice);
        self.save(choices)
    }

    fn save(&mut self, choices: BTreeMap<PluginId, Choice>) -> Result<()> {
        let json = serde_json::to_vec_pretty(&choices).map_err(io::Error::from)?;
        self.path.parent().map_or(Ok(()), fs::create_dir_all)?;
        replace(&self.path, &[&json])?;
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
}

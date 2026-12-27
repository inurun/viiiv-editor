use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::folder::replace;
use crate::http::Origin;
use crate::manifest::{Capability, Manifest, PluginId, Tier};

/// What a loaded plugin may use. The default is nothing.
#[derive(Clone, Debug, Default)]
pub struct Grant {
    pub approved: BTreeSet<Capability>,
    /// Servers that a person chose instead of the declared ones, by endpoint name.
    pub origins: BTreeMap<String, Origin>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Choice {
    /// A plugin from another source inherits nothing.
    tier: Tier,
    approved: BTreeSet<Capability>,
    origins: BTreeMap<String, Origin>,
}

/// What a person decided about plugins on this PC. The file must be out of reach of plugins and jobs.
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
        manifest.tier == Tier::BuiltIn || self.choice(manifest).is_some()
    }

    pub fn enable(&mut self, manifest: &Manifest) -> Result<()> {
        self.change(manifest, |_| {})
    }

    /// Forgets every decision about the plugin.
    pub fn disable(&mut self, manifest: &Manifest) -> Result<()> {
        let mut choices = self.choices.clone();
        choices.remove(&manifest.id);
        self.save(choices)
    }

    /// `shown` is what the person saw when approving.
    pub fn approve(&mut self, manifest: &Manifest, shown: &BTreeSet<Capability>) -> Result<()> {
        self.change(manifest, |choice| {
            choice.approved.extend(&manifest.capabilities & shown);
        })
    }

    pub fn revoke(&mut self, manifest: &Manifest) -> Result<()> {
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
            let reason = format!("endpoint {endpoint:?} is not declared");
            return Err(Error::InvalidRequest(reason));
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
            approved: &manifest.capabilities & &choice.approved,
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
            approved: BTreeSet::new(),
            origins: BTreeMap::new(),
        });
        change(&mut choice);
        // An approval for an older declaration must not come back with an older version.
        choice.approved = &choice.approved & &manifest.capabilities;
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
            r#"{{"id":"{id}","version":"1.0.0","tier":"{tier}","namespace":"test","capabilities":[{endpoint}{reads}]}}"#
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
        settings.disable(&manifest).unwrap();
        assert!(!settings.is_enabled(&manifest));

        settings.approve(&manifest, &manifest.capabilities).unwrap();
        fs::write(&path, "{").unwrap();
        let settings = Settings::open(path).unwrap();
        assert_eq!(settings.pending(&manifest).len(), 1);
    }
}

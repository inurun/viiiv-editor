use std::collections::BTreeMap;

use crate::error::{Error, Result};
use crate::manifest::{Manifest, PluginId};
use crate::runtime::Installed;

/// The installed plugins. No two share an id, which approvals belong to, or a namespace, which only one may write.
#[derive(Default)]
pub struct Registry(BTreeMap<PluginId, Installed>);

impl Registry {
    pub fn add(&mut self, installed: Installed) -> Result<()> {
        let id = &installed.manifest().id;
        if self.0.contains_key(id) {
            return Err(Error::Taken(id.as_str().to_owned()));
        }
        self.put(installed)
    }

    /// Takes the place of the plugin with the same id and tier, if there is one.
    pub fn put(&mut self, installed: Installed) -> Result<()> {
        self.check(installed.manifest())?;
        self.0.insert(installed.manifest().id.clone(), installed);
        Ok(())
    }

    /// Whether `put` accepts the plugin.
    pub fn check(&self, manifest: &Manifest) -> Result<()> {
        let old = self.0.get(&manifest.id).map(Installed::manifest);
        if old.is_some_and(|old| old.tier != manifest.tier) {
            return Err(Error::Taken(manifest.id.as_str().to_owned()));
        }
        let mut others = self.0.values().map(Installed::manifest);
        if others.any(|other| manifest.clashes_with(other)) {
            return Err(Error::Taken(manifest.namespace.as_str().to_owned()));
        }
        Ok(())
    }

    pub fn remove(&mut self, id: &PluginId) {
        self.0.remove(id);
    }

    pub fn get(&self, id: &PluginId) -> Option<&Installed> {
        self.0.get(id)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Installed> {
        self.0.values()
    }
}

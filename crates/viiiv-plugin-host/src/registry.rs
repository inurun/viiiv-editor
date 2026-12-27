use std::collections::BTreeMap;

use crate::error::{Error, Result};
use crate::manifest::PluginId;
use crate::runtime::Installed;

/// The installed plugins. No two share an id, which approvals belong to, or a namespace, which only one may write.
#[derive(Default)]
pub struct Registry(BTreeMap<PluginId, Installed>);

impl Registry {
    pub fn add(&mut self, installed: Installed) -> Result<()> {
        let manifest = installed.manifest();
        if self.0.contains_key(&manifest.id) {
            return Err(Error::Taken(manifest.id.as_str().to_owned()));
        }
        let mut others = self.0.values().map(Installed::manifest);
        if others.any(|other| other.namespace == manifest.namespace) {
            return Err(Error::Taken(manifest.namespace.as_str().to_owned()));
        }
        self.0.insert(manifest.id.clone(), installed);
        Ok(())
    }

    pub fn get(&self, id: &PluginId) -> Option<&Installed> {
        self.0.get(id)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Installed> {
        self.0.values()
    }
}

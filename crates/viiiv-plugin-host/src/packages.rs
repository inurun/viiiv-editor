use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::cache::WasmHash;
use crate::error::Result;
use crate::folder::{TEMPORARY, replace};
use crate::manifest::{PluginId, Tier};

const INDEX: &str = "installed.json";
const EXTENSION: &str = "wasm";

/// Who vouches for a plugin.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Source {
    Catalog,
    /// Nobody. It came from a URL or a file that a person named.
    Sideload,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Package {
    pub tier: Tier,
    pub source: Source,
    pub sha256: WasmHash,
}

/// The installed Wasm files, named by their content, and the index that says which are in use.
/// The index changes at once, so an interrupted update leaves the old version.
pub struct Packages {
    dir: PathBuf,
    index: BTreeMap<PluginId, Package>,
}

impl Packages {
    /// A damaged index counts as no plugins, so they have to be installed again.
    pub fn open(dir: PathBuf) -> io::Result<Self> {
        fs::create_dir_all(&dir)?;
        let index = match fs::read(dir.join(INDEX)) {
            Ok(json) => serde_json::from_slice(&json).unwrap_or_default(),
            Err(error) if error.kind() == io::ErrorKind::NotFound => BTreeMap::new(),
            Err(error) => return Err(error),
        };
        Ok(Self { dir, index })
    }

    pub fn iter(&self) -> impl Iterator<Item = (&PluginId, &Package)> {
        self.index.iter()
    }

    pub fn get(&self, id: &PluginId) -> Option<&Package> {
        self.index.get(id)
    }

    pub fn path(&self, sha256: WasmHash) -> PathBuf {
        path(&self.dir, sha256)
    }

    pub fn put(&mut self, id: PluginId, package: Package) -> Result<()> {
        let mut index = self.index.clone();
        index.insert(id, package);
        self.save(index)
    }

    pub fn remove(&mut self, id: &PluginId) -> Result<()> {
        let mut index = self.index.clone();
        index.remove(id);
        self.save(index)
    }

    /// Deletes files that no installed plugin uses, also what an interrupted write left. No file may be on its way into the index.
    pub fn sweep(&self) -> io::Result<()> {
        let used: Vec<_> = self.index.values().map(|p| self.path(p.sha256)).collect();
        for file in fs::read_dir(&self.dir)? {
            let path = file?.path();
            let is_ours = |extension| extension == EXTENSION || extension == TEMPORARY;
            if path.extension().is_some_and(is_ours) && !used.contains(&path) {
                fs::remove_file(path)?;
            }
        }
        Ok(())
    }

    fn save(&mut self, index: BTreeMap<PluginId, Package>) -> Result<()> {
        let json = serde_json::to_vec_pretty(&index).map_err(io::Error::from)?;
        replace(&self.dir.join(INDEX), &[&json])?;
        self.index = index;
        Ok(())
    }
}

/// Writes a file that is not in use until `Packages::put` names it.
pub fn stage(dir: &Path, wasm: &[u8]) -> io::Result<(PathBuf, WasmHash)> {
    let sha256 = WasmHash::of(wasm);
    let path = path(dir, sha256);
    replace(&path, &[wasm])?;
    Ok((path, sha256))
}

fn path(dir: &Path, sha256: WasmHash) -> PathBuf {
    dir.join(sha256.to_string()).with_added_extension(EXTENSION)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_indexed_files_survive_and_damage_counts_as_none() {
        let dir = tempfile::tempdir().unwrap();
        let open = || Packages::open(dir.path().to_owned()).unwrap();
        let id = PluginId::try_from("com.example.test".to_owned()).unwrap();
        let (old, _) = stage(dir.path(), b"old").unwrap();
        let (new, sha256) = stage(dir.path(), b"new").unwrap();
        let package = Package {
            tier: Tier::Verified,
            source: Source::Catalog,
            sha256,
        };
        let half = new.with_added_extension("1-1.tmp");
        fs::write(&half, "ne").unwrap();
        let mut packages = open();
        packages.put(id.clone(), package).unwrap();
        packages.sweep().unwrap();
        assert!(!old.exists() && !half.exists() && new.exists());
        assert_eq!(open().get(&id), Some(&package));

        packages.remove(&id).unwrap();
        packages.sweep().unwrap();
        assert!(!new.exists());
        fs::write(dir.path().join(INDEX), "{").unwrap();
        assert_eq!(open().iter().count(), 0);
    }
}

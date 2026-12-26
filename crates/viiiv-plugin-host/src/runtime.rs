use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use wasmtime::component::{Component, Linker};
use wasmtime::{Config, Engine};

use crate::bindings::PluginPre;
use crate::cache::{Cache, WasmHash};
use crate::clock::Clock;
use crate::error::{Error, Result};
use crate::job::Folders;
use crate::manifest::{Capability, Manifest, Tier};
use crate::message::Access;
use crate::plugin::Plugin;
use crate::sandbox::{Machine, Sandbox, Usage};

const MAX_WASM_BYTES: u64 = 16 << 20;

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// For one call.
    pub time: Duration,
    /// For one plugin.
    pub memory_bytes: usize,
    /// For the result of one call.
    pub result_bytes: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            time: Duration::from_millis(50),
            memory_bytes: 64 << 20,
            result_bytes: 4 << 20,
        }
    }
}

/// A plugin that costs only its manifest until it is loaded.
#[derive(Clone, Debug)]
pub struct Installed {
    wasm: PathBuf,
    hash: WasmHash,
    manifest: Manifest,
}

impl Installed {
    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }
}

pub struct Runtime {
    machine: Arc<Machine>,
    cache: Cache,
}

impl Runtime {
    /// No plugin and no job may be able to write to `cache_dir`, because it holds native code.
    pub fn open(cache_dir: &Path, limits: Limits) -> Result<Self> {
        let mut config = Config::new();
        config.epoch_interruption(true);
        let engine = Engine::new(&config).map_err(invalid)?;
        Ok(Self {
            cache: Cache::open(cache_dir, &engine)?,
            machine: Arc::new(Machine {
                clock: Clock::start(engine.clone(), limits.time)?,
                engine,
                limits,
            }),
        })
    }

    /// `source` is where the file came from. A plugin cannot claim another tier.
    pub fn inspect(&self, wasm: &Path, source: Tier) -> Result<Installed> {
        let bytes = read(wasm)?;
        let hash = WasmHash::of(&bytes);
        let manifest = match self.cache.manifest(hash) {
            Some(manifest) => manifest,
            None => {
                let component = self.component(hash, || Ok(bytes))?;
                let mut sandbox =
                    Sandbox::new(self.machine.clone(), &component).map_err(Error::Failed)?;
                let manifest = Manifest::try_from(sandbox.describe()?)?;
                let _ = self.cache.store_manifest(hash, &manifest);
                manifest
            }
        };
        if manifest.tier != source {
            let reason = format!("claims {:?} but comes from {source:?}", manifest.tier);
            return Err(Error::InvalidManifest(reason));
        }
        Ok(Installed {
            wasm: wasm.to_owned(),
            hash,
            manifest,
        })
    }

    /// Compiles the plugin again if the cache does not have it.
    pub fn load(
        &self,
        installed: &Installed,
        approved: &BTreeSet<Capability>,
        folders: Folders,
    ) -> Result<Plugin> {
        let component = self.component(installed.hash, || {
            let bytes = read(&installed.wasm)?;
            if WasmHash::of(&bytes) == installed.hash {
                Ok(bytes)
            } else {
                Err(Error::InvalidComponent("changed since inspected".into()))
            }
        })?;
        let manifest = installed.manifest.clone();
        let access = Access {
            approved: &manifest.capabilities & approved,
            manifest,
            folders,
        };
        Plugin::start(self.machine.clone(), component, access)
    }

    fn component(
        &self,
        hash: WasmHash,
        wasm: impl FnOnce() -> Result<Vec<u8>>,
    ) -> Result<PluginPre<Usage>> {
        let engine = &self.machine.engine;
        let component = match self.cache.component(hash, engine) {
            Some(component) => component,
            None => {
                let component = Component::from_binary(engine, &wasm()?).map_err(invalid)?;
                let _ = self.cache.store_component(hash, &component);
                component
            }
        };
        let without_imports = Linker::new(engine).instantiate_pre(&component);
        without_imports.and_then(PluginPre::new).map_err(invalid)
    }
}

fn read(wasm: &Path) -> Result<Vec<u8>> {
    if fs::metadata(wasm)?.len() > MAX_WASM_BYTES {
        return Err(Error::InvalidComponent("too large".to_owned()));
    }
    Ok(fs::read(wasm)?)
}

fn invalid(error: wasmtime::Error) -> Error {
    Error::InvalidComponent(format!("{error:#}"))
}

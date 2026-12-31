use std::borrow::Cow;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use wasmtime::component::{Component, Linker};
use wasmtime::{Config, Engine};

use crate::bindings::PluginPre;
use crate::cache::{Cache, WasmHash};
use crate::clock::Clock;
use crate::command::Programs;
use crate::error::{Error, Result};
use crate::folder::Folders;
use crate::manifest::{Manifest, Tier};
use crate::message::Access;
use crate::plugin::Plugin;
use crate::sandbox::{Machine, Sandbox, Usage};
use crate::settings::Grant;

pub(crate) const MAX_WASM_BYTES: u64 = 16 << 20;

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

#[derive(Clone, Debug)]
pub enum Wasm {
    File(PathBuf),
    Embedded(&'static [u8]),
}

impl<P: AsRef<Path> + ?Sized> From<&P> for Wasm {
    fn from(path: &P) -> Self {
        Self::File(path.as_ref().to_owned())
    }
}

impl Wasm {
    fn read(&self) -> Result<Cow<'static, [u8]>> {
        match self {
            Self::Embedded(bytes) => Ok(Cow::Borrowed(bytes)),
            Self::File(path) => Ok(Cow::Owned(read_wasm(path)?)),
        }
    }
}

pub fn read_wasm(path: &Path) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    // Opening something else, such as a pipe, may wait forever.
    if !fs::metadata(path)?.is_file() {
        return Err(Error::InvalidComponent("not a file".to_owned()));
    }
    let limited = &mut File::open(path)?.take(MAX_WASM_BYTES + 1);
    limited.read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_WASM_BYTES {
        return Err(Error::InvalidComponent("too large".to_owned()));
    }
    Ok(bytes)
}

/// A plugin that costs only its manifest until it is loaded.
#[derive(Clone, Debug)]
pub struct Installed {
    wasm: Wasm,
    hash: WasmHash,
    manifest: Manifest,
}

impl Installed {
    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    pub fn sha256(&self) -> WasmHash {
        self.hash
    }

    pub fn wasm(&self) -> Result<Cow<'static, [u8]>> {
        self.wasm.read()
    }
}

pub struct Runtime {
    machine: Arc<Machine>,
    cache: Cache,
    programs: Arc<Programs>,
}

impl Runtime {
    /// No plugin and no job may be able to write to `cache_dir`, because it holds native code.
    pub fn open(cache_dir: &Path, limits: Limits) -> Result<Self> {
        let mut config = Config::new();
        config.epoch_interruption(true);
        let engine = Engine::new(&config).map_err(invalid)?;
        Ok(Self {
            cache: Cache::open(cache_dir, &engine)?,
            programs: Arc::default(),
            machine: Arc::new(Machine {
                clock: Clock::start(engine.clone(), limits.time)?,
                engine,
                limits,
            }),
        })
    }

    /// Ends the programs that plugins run, and lets them start no other.
    pub fn stop_programs(&self) {
        self.programs.stop();
    }

    /// Deletes the cache of every plugin that is not in `used`.
    pub fn sweep(&self, used: &[WasmHash]) -> io::Result<()> {
        self.cache.sweep(used)
    }

    /// `source` is where the file came from. A plugin cannot claim another tier.
    pub fn inspect(&self, wasm: impl Into<Wasm>, source: Tier) -> Result<Installed> {
        let wasm = wasm.into();
        let bytes = wasm.read()?;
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
            wasm,
            hash,
            manifest,
        })
    }

    /// Compiles the plugin again if the cache does not have it. The plugin sees `script_id`, so it
    /// must hold no path. Plugin data is shared, so no two scripts of a PC may have the same one.
    pub fn load(
        &self,
        installed: &Installed,
        grant: Grant,
        folders: Folders,
        script_id: String,
    ) -> Result<Plugin> {
        let component = self.component(installed.hash, || {
            let bytes = installed.wasm.read()?;
            if WasmHash::of(&bytes) == installed.hash {
                Ok(bytes)
            } else {
                Err(Error::InvalidComponent("changed since inspected".into()))
            }
        })?;
        let manifest = installed.manifest.clone();
        let access = Access {
            grant: Grant {
                approved: &manifest.capabilities & &grant.approved,
                ..grant
            },
            manifest,
            folders,
            script_id,
            programs: self.programs.clone(),
        };
        Plugin::start(self.machine.clone(), component, access)
    }

    fn component(
        &self,
        hash: WasmHash,
        wasm: impl FnOnce() -> Result<Cow<'static, [u8]>>,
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

fn invalid(error: wasmtime::Error) -> Error {
    Error::InvalidComponent(format!("{error:#}"))
}

use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::io;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use wasmtime::Engine;
use wasmtime::component::Component;

use crate::error::Result;
use crate::folder::replace;
use crate::manifest::Manifest;

const DIGEST_BYTES: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct WasmHash([u8; DIGEST_BYTES]);

impl WasmHash {
    pub(crate) fn of(wasm: &[u8]) -> Self {
        Self(Sha256::digest(wasm).into())
    }
}

/// Holds only what can be rebuilt from the Wasm files, so callers may ignore a failed store. Entries of another wasmtime version are never found.
pub(crate) struct Cache {
    dir: PathBuf,
    compatibility: u64,
}

impl Cache {
    pub(crate) fn open(dir: &Path, engine: &Engine) -> io::Result<Self> {
        fs::create_dir_all(dir)?;
        let mut hasher = DefaultHasher::new();
        engine.precompile_compatibility_hash().hash(&mut hasher);
        Ok(Self {
            dir: dir.to_owned(),
            compatibility: hasher.finish(),
        })
    }

    pub(crate) fn manifest(&self, hash: WasmHash) -> Option<Manifest> {
        let json = fs::read(self.path(hash, "json")).ok()?;
        serde_json::from_slice(&json).ok()
    }

    pub(crate) fn store_manifest(&self, hash: WasmHash, manifest: &Manifest) -> io::Result<()> {
        replace(
            &self.path(hash, "json"),
            &[&serde_json::to_vec_pretty(manifest)?],
        )
    }

    pub(crate) fn component(&self, hash: WasmHash, engine: &Engine) -> Option<Component> {
        let file = fs::read(self.path(hash, "cwasm")).ok()?;
        let (digest, code) = file.split_first_chunk::<DIGEST_BYTES>()?;
        if WasmHash::of(code).0 != *digest {
            return None;
        }
        #[allow(
            unsafe_code,
            reason = "wasmtime has no safe way to load precompiled code"
        )]
        // SAFETY: the digest shows that these are the complete bytes that `store_component` wrote,
        // and no plugin can write to this folder.
        unsafe { Component::deserialize(engine, code) }.ok()
    }

    pub(crate) fn store_component(&self, hash: WasmHash, component: &Component) -> Result<()> {
        let code = component
            .serialize()
            .map_err(|error| io::Error::other(error.to_string()))?;
        let digest = WasmHash::of(&code).0;
        Ok(replace(&self.path(hash, "cwasm"), &[&digest, &code])?)
    }

    fn path(&self, WasmHash(hash): WasmHash, extension: &str) -> PathBuf {
        let hash: String = hash.iter().map(|byte| format!("{byte:02x}")).collect();
        let compatibility = self.compatibility;
        self.dir
            .join(format!("{hash}-{compatibility:016x}.{extension}"))
    }
}

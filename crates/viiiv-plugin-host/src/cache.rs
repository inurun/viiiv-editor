use std::collections::HashSet;
use std::collections::hash_map::DefaultHasher;
use std::fmt;
use std::fs;
use std::hash::{Hash, Hasher};
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use wasmtime::Engine;
use wasmtime::component::Component;

use crate::error::{Error, Result};
use crate::folder::replace;
use crate::manifest::Manifest;

const DIGEST_BYTES: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct WasmHash([u8; DIGEST_BYTES]);

impl WasmHash {
    pub fn of(wasm: &[u8]) -> Self {
        Self(Sha256::digest(wasm).into())
    }
}

impl fmt::Display for WasmHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}

impl From<WasmHash> for String {
    fn from(hash: WasmHash) -> Self {
        hash.to_string()
    }
}

impl TryFrom<String> for WasmHash {
    type Error = Error;

    fn try_from(text: String) -> Result<Self> {
        let digit = |byte: &u8| match byte {
            b'0'..=b'9' => Some(byte - b'0'),
            b'a'..=b'f' => Some(byte - b'a' + 10),
            _ => None,
        };
        let pairs = text.as_bytes().chunks_exact(2);
        let bytes: Option<Vec<_>> = pairs
            .map(|p| Some(digit(&p[0])? << 4 | digit(&p[1])?))
            .collect();
        let hash = bytes.filter(|_| text.len() == DIGEST_BYTES * 2);
        let hash = hash.and_then(|bytes| bytes.try_into().ok());
        hash.map(Self)
            .ok_or_else(|| Error::InvalidCatalog("not a SHA-256 in lowercase hex".to_owned()))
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

    /// Deletes what belongs to no plugin in `used` or to another wasmtime version.
    pub(crate) fn sweep(&self, used: &[WasmHash]) -> io::Result<()> {
        let extensions = ["json", "cwasm"];
        let used = used.iter();
        let used: HashSet<_> = used
            .flat_map(|hash| extensions.map(|extension| self.path(*hash, extension)))
            .collect();
        for file in fs::read_dir(&self.dir)? {
            let path = file?.path();
            if !used.contains(&path) {
                fs::remove_file(path)?;
            }
        }
        Ok(())
    }

    fn path(&self, hash: WasmHash, extension: &str) -> PathBuf {
        let compatibility = self.compatibility;
        self.dir
            .join(format!("{hash}-{compatibility:016x}.{extension}"))
    }
}

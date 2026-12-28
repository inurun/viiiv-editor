use std::collections::HashSet;
use std::time::Duration;

use semver::Version;
use serde::{Deserialize, Serialize};

use crate::address::Address;
use crate::cache::WasmHash;
use crate::error::{Error, Result};
use crate::manifest::{Manifest, PluginId, Tier};
use crate::runtime::MAX_WASM_BYTES;
use crate::text::is_shown;

const FORMAT: u32 = 1;
const MAX_CATALOG_BYTES: u64 = 1 << 20;
const MAX_NAME_CHARS: usize = 100;
const MAX_DESCRIPTION_CHARS: usize = 500;
const CATALOG_LIMIT: Duration = Duration::from_secs(20);
const WASM_LIMIT: Duration = Duration::from_mins(3);

/// One plugin that the store offers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Unchecked")]
pub struct Entry {
    pub id: PluginId,
    pub version: Version,
    pub tier: Tier,
    pub name: String,
    pub description: String,
    /// Seen from the address of the catalog.
    pub url: String,
    pub sha256: WasmHash,
}

#[derive(Deserialize)]
struct Unchecked {
    id: PluginId,
    version: Version,
    tier: Tier,
    name: String,
    description: String,
    url: String,
    sha256: WasmHash,
}

impl TryFrom<Unchecked> for Entry {
    type Error = Error;

    fn try_from(entry: Unchecked) -> Result<Self> {
        let Unchecked {
            id,
            version,
            tier,
            name,
            description,
            url,
            sha256,
        } = entry;
        tier.check(&id)?;
        if name.is_empty()
            || !is_shown(&name, MAX_NAME_CHARS)
            || !is_shown(&description, MAX_DESCRIPTION_CHARS)
        {
            let reason = format!("name or description of {:?}", id.as_str());
            return Err(Error::InvalidCatalog(reason));
        }
        Ok(Self {
            id,
            version,
            tier,
            name,
            description,
            url,
            sha256,
        })
    }
}

impl Entry {
    /// Whether the downloaded plugin is what the store has shown.
    pub fn describes(&self, manifest: &Manifest) -> Result<()> {
        if (&self.id, &self.version, self.tier) == (&manifest.id, &manifest.version, manifest.tier)
        {
            return Ok(());
        }
        let reason = format!("{:?} is another plugin", self.id.as_str());
        Err(Error::InvalidCatalog(reason))
    }
}

#[derive(Deserialize)]
struct File {
    format: u32,
    plugins: Vec<Entry>,
}

/// The plugins that a source offers. Whoever controls the address decides about the tiers.
#[derive(Clone, Debug)]
pub struct Catalog {
    address: Address,
    entries: Vec<Entry>,
}

impl Catalog {
    pub fn fetch(address: &Address) -> Result<Self> {
        let json = address.fetch(MAX_CATALOG_BYTES, CATALOG_LIMIT)?;
        Self::parse(address.clone(), &json)
    }

    fn parse(address: Address, json: &[u8]) -> Result<Self> {
        let invalid = |error: serde_json::Error| Error::InvalidCatalog(error.to_string());
        let File { format, plugins } = serde_json::from_slice(json).map_err(invalid)?;
        if format != FORMAT {
            return Err(Error::InvalidCatalog(format!("format {format}")));
        }
        let mut ids = HashSet::new();
        for Entry { id, url, .. } in &plugins {
            if !ids.insert(id) {
                return Err(Error::InvalidCatalog(format!("{:?} twice", id.as_str())));
            }
            if !address.follow(url)?.names_wasm() {
                return Err(Error::InvalidCatalog(format!("url of {:?}", id.as_str())));
            }
        }
        Ok(Self {
            address,
            entries: plugins,
        })
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn download(&self, entry: &Entry) -> Result<Vec<u8>> {
        let bytes = download(&self.address.follow(&entry.url)?)?;
        if WasmHash::of(&bytes) == entry.sha256 {
            Ok(bytes)
        } else {
            Err(Error::Changed)
        }
    }
}

/// Gets a plugin that no catalog vouches for.
pub fn download(address: &Address) -> Result<Vec<u8>> {
    address.fetch(MAX_WASM_BYTES, WASM_LIMIT)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn entry() -> Value {
        json!({
            "id": "com.example.test",
            "version": "1.0.0",
            "tier": "verified",
            "name": "Test",
            "description": "",
            "url": "test.wasm",
            "sha256": "ab".repeat(32),
        })
    }

    fn parse(format: u32, plugins: &Value) -> Result<Catalog> {
        let json = json!({ "format": format, "plugins": plugins }).to_string();
        let address = Address::parse("https://example.com/plugins.json").unwrap();
        Catalog::parse(address, json.as_bytes())
    }

    #[test]
    fn a_catalog_offers_plugins_of_every_tier() {
        let tiers = [
            ("built-in", "viiiv.a"),
            ("official", "viiiv.b"),
            ("verified", "com.example.a"),
            ("third-party", "com.example.b"),
        ];
        let entries = tiers.map(|(tier, id)| {
            let mut entry = entry();
            entry["id"] = id.into();
            entry["tier"] = tier.into();
            entry
        });
        let catalog = parse(1, &json!(entries)).unwrap();
        assert_eq!(catalog.entries().len(), 4);
        assert!(parse(1, &json!([])).unwrap().entries().is_empty());
    }

    #[test]
    fn broken_or_dishonest_entries_are_refused() {
        for (key, value) in [
            ("id", json!("viiiv.test")),
            ("tier", json!("official")),
            ("tier", json!("trusted")),
            ("version", json!("1")),
            ("name", json!("")),
            ("name", json!("a\u{1b}[31m")),
            ("name", json!("Official\u{202e}")),
            ("name", json!("\u{200b}")),
            ("description", json!("a\u{2066}b")),
            ("description", json!("a".repeat(501))),
            ("url", json!("http://127.0.0.1:1/test.wasm")),
            ("url", json!("file:///test.wasm")),
            ("url", json!("test.exe")),
            ("sha256", json!("ab")),
            ("sha256", json!("zz".repeat(32))),
        ] {
            let mut entry = entry();
            entry[key] = value.clone();
            assert!(parse(1, &json!([entry])).is_err(), "{key}: {value}");
        }
        assert!(parse(2, &json!([])).is_err());
        assert!(parse(1, &json!([entry(), entry()])).is_err());
    }
}

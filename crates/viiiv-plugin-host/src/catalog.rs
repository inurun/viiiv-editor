use std::collections::HashSet;
use std::time::Duration;

use semver::Version;
use serde::{Deserialize, Serialize};

use crate::address::Address;
use crate::cache::WasmHash;
use crate::error::{Error, Result};
use crate::manifest::{Manifest, PluginId, Tier};
use crate::runtime::MAX_WASM_BYTES;
use crate::signature::CatalogKey;
use crate::surface::Surface;
use crate::text::Text;
use crate::texts;

/// The catalog of the last release.
pub const OFFICIAL_CATALOG: &str =
    "https://github.com/viiiv-app/viiiv-editor/releases/latest/download/plugins.json";
/// Whoever has the private half decides about the tiers of plugins. Empty until that key exists.
pub const OFFICIAL_CATALOG_KEY: &str = "";

const FORMAT: u32 = 1;
const MAX_CATALOG_BYTES: u64 = 1 << 20;
const MAX_SIGNATURE_BYTES: u64 = 4 << 10;
const MAX_NAME_CHARS: usize = 100;
const MAX_DESCRIPTION_CHARS: usize = 500;
const CATALOG_LIMIT: Duration = Duration::from_secs(20);
const WASM_LIMIT: Duration = Duration::from_mins(3);

/// Where a person looks for a plugin in the store.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Category {
    Speakers,
    Writing,
    Visuals,
    Export,
    /// Also one that only a newer app knows.
    #[serde(other)]
    Other,
}

impl Category {
    /// For a plugin that no catalog describes.
    pub fn of(surfaces: &[Surface]) -> Self {
        if surfaces.contains(&Surface::SpeakerPicker) {
            Self::Speakers
        } else if surfaces.contains(&Surface::ExportTarget) {
            Self::Export
        } else if surfaces.contains(&Surface::ReviewPanel) {
            Self::Writing
        } else {
            Self::Other
        }
    }
}

/// One plugin that the store offers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Unchecked")]
pub struct Entry {
    pub id: PluginId,
    pub version: Version,
    pub tier: Tier,
    pub name: Text,
    pub description: Text,
    pub category: Category,
    /// Where it shows something. Nothing if the catalog does not say.
    pub surfaces: Vec<Surface>,
    /// Seen from the address of the catalog.
    pub url: String,
    pub sha256: WasmHash,
}

#[derive(Deserialize)]
struct Unchecked {
    id: PluginId,
    version: Version,
    tier: Tier,
    name: Text,
    description: Text,
    category: Option<Category>,
    #[serde(default)]
    surfaces: Vec<Known>,
    url: String,
    sha256: WasmHash,
}

/// A surface of a newer app does not make the whole catalog useless.
#[derive(Deserialize)]
#[serde(untagged)]
enum Known {
    Surface(Surface),
    Other(serde::de::IgnoredAny),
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
            category,
            surfaces,
            url,
            sha256,
        } = entry;
        tier.check(&id)?;
        let is_described = description == Text::Plain(String::new())
            || description.is_shown(MAX_DESCRIPTION_CHARS);
        if !name.is_shown(MAX_NAME_CHARS) || !is_described {
            let reason = format!("name or description of {:?}", id.as_str());
            return Err(Error::InvalidCatalog(reason));
        }
        let surfaces = surfaces.into_iter().filter_map(|surface| match surface {
            Known::Surface(surface) => Some(surface),
            Known::Other(_) => None,
        });
        let surfaces: Vec<_> = surfaces.collect();
        Ok(Self {
            id,
            version,
            tier,
            name,
            description,
            category: category.unwrap_or_else(|| Category::of(&surfaces)),
            surfaces,
            url,
            sha256,
        })
    }
}

impl Entry {
    /// Whether the downloaded plugin is what the store has shown.
    pub fn describes(&self, manifest: &Manifest) -> Result<()> {
        let shown: HashSet<_> = self.surfaces.iter().copied().collect();
        let is_same = self.id == manifest.id
            && self.version == manifest.version
            && self.tier == manifest.tier
            && (shown.is_empty() || shown == manifest.surfaces.iter().copied().collect());
        if is_same {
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

/// The plugins that a source offers. Its signature covers the SHA-256 of every plugin too.
#[derive(Clone, Debug)]
pub struct Catalog {
    address: Address,
    entries: Vec<Entry>,
}

impl Catalog {
    /// The signature is next to the catalog, in a file whose name ends with `.sig`.
    pub fn fetch(address: &Address, key: &CatalogKey) -> Result<Self> {
        let json = address.fetch(MAX_CATALOG_BYTES, CATALOG_LIMIT)?;
        let signature = address
            .signature()?
            .fetch(MAX_SIGNATURE_BYTES, CATALOG_LIMIT);
        let signature = signature.map_err(|error| match error {
            Error::Download(reason) if reason == texts::not_published() => Error::Unsigned,
            error => error,
        })?;
        Self::open(address.clone(), &json, &signature, key)
    }

    /// Nothing is read of a catalog that is not signed.
    pub fn open(address: Address, json: &[u8], signature: &[u8], key: &CatalogKey) -> Result<Self> {
        key.verify(json, signature)?;
        Self::parse(address, json)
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

    #[test]
    fn the_official_key_is_empty_or_can_verify() {
        assert!(OFFICIAL_CATALOG_KEY.is_empty() || CatalogKey::parse(OFFICIAL_CATALOG_KEY).is_ok());
    }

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
    fn an_entry_may_have_translations() {
        let mut entry = entry();
        entry["name"] = json!({ "en": "Test", "ja": "テスト" });
        let catalog = parse(1, &json!([entry])).unwrap();
        let Entry {
            name, description, ..
        } = &catalog.entries()[0];
        assert_eq!((name.get("ja"), name.get("fr")), ("テスト", "Test"));
        assert_eq!(description.get("ja"), "");
    }

    #[test]
    fn an_entry_may_tell_its_category_and_what_it_adds() {
        let read = |category: Value, surfaces: Value| {
            let mut entry = entry();
            entry["category"] = category;
            entry["surfaces"] = surfaces;
            let entry = parse(1, &json!([entry])).unwrap().entries()[0].clone();
            (entry.category, entry.surfaces)
        };
        let told = read(json!("visuals"), json!(["inspector", "timeline-track"]));
        let surfaces = vec![Surface::Inspector, Surface::TimelineTrack];
        assert_eq!(told, (Category::Visuals, surfaces));
        let newer = read(json!("newer"), json!(["newer", "drawer"]));
        assert_eq!(newer, (Category::Other, vec![Surface::Drawer]));
        let guessed = read(Value::Null, json!(["export-target"]));
        assert_eq!(guessed, (Category::Export, vec![Surface::ExportTarget]));
        let old = parse(1, &json!([entry()])).unwrap().entries()[0].clone();
        assert_eq!((old.category, old.surfaces), (Category::Other, Vec::new()));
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
            ("description", json!({ "ja": "a" })),
            ("name", json!({ "en": "a", "ja": "" })),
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

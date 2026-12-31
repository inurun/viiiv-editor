use std::fs;
use std::io::{self, Cursor};
use std::path::Path;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use minisign::{KeyPair, PublicKey, SecretKey, SecretKeyBox};
use viiiv_plugin_host::{
    Address, Catalog, CatalogKey, Error, Limits, OFFICIAL_CATALOG, Result, Runtime, WasmHash,
};

const CATALOG: &str = "plugins.json";

/// Signs catalogs with a key that `tauri signer generate` has made.
pub struct Signer {
    secret: SecretKey,
    public: PublicKey,
}

impl Signer {
    /// `secret` is the content of the file with the private key. An empty `password` means none.
    pub fn open(secret: &str, password: &str) -> Result<Self> {
        let text = STANDARD.decode(secret.trim()).map_err(io::Error::other)?;
        let text = String::from_utf8(text).map_err(io::Error::other)?;
        let secret = SecretKeyBox::from_string(&text)
            .and_then(|key| key.into_secret_key(Some(password.to_owned())))
            .map_err(io::Error::other)?;
        let public = PublicKey::from_secret_key(&secret).map_err(io::Error::other)?;
        Ok(Self { secret, public })
    }

    /// A key that is gone with the process, for tests.
    pub fn generate() -> Result<Self> {
        let pair = KeyPair::generate_unencrypted_keypair().map_err(io::Error::other)?;
        Ok(Self {
            secret: pair.sk,
            public: pair.pk,
        })
    }

    /// The public key as an app has to be given it.
    pub fn public(&self) -> Result<String> {
        let key = self.public.to_box().map_err(io::Error::other)?;
        Ok(STANDARD.encode(key.into_string()))
    }

    /// The content of the `.sig` file next to a catalog.
    pub fn sign(&self, catalog: &[u8]) -> Result<String> {
        let comment = Some("viiiv plugin catalog");
        let signed = minisign::sign(
            Some(&self.public),
            &self.secret,
            Cursor::new(catalog),
            comment,
            comment,
        );
        let signature = signed.map_err(io::Error::other)?;
        Ok(STANDARD.encode(signature.into_string()))
    }

    /// Writes `plugins.json.sig` to `folder`, which holds `plugins.json` and every file that it names.
    /// Nothing is signed that an app with `key` would refuse. Returns the number of plugins.
    pub fn release(&self, folder: &Path, key: &str) -> Result<usize> {
        let json = fs::read(folder.join(CATALOG))?;
        let signature = self.sign(&json)?;
        let address = Address::parse(OFFICIAL_CATALOG)?;
        let key = CatalogKey::parse(key)?;
        let catalog = Catalog::open(address, &json, signature.as_bytes(), &key)?;
        let work = tempfile::tempdir()?;
        let runtime = Runtime::open(work.path(), Limits::default())?;
        for entry in catalog.entries() {
            let name = entry.url.rsplit('/').next().unwrap_or_default();
            let file = folder.join(name);
            if WasmHash::of(&fs::read(&file)?) != entry.sha256 {
                return Err(Error::InvalidCatalog(format!("sha256 of {name}")));
            }
            entry.describes(runtime.inspect(&file, entry.tier)?.manifest())?;
        }
        fs::write(folder.join(CATALOG).with_added_extension("sig"), signature)?;
        Ok(catalog.entries().len())
    }
}

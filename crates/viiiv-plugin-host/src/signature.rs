use std::io::{Error as IoError, ErrorKind};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use minisign_verify::{PublicKey, Signature};

use crate::error::{Error, Result};

/// The public half of the key that signs the catalog. It is written as `tauri signer generate` does.
#[derive(Clone, Debug)]
pub struct CatalogKey(PublicKey);

impl CatalogKey {
    pub fn parse(text: &str) -> Result<Self> {
        let key = unwrap(text).and_then(|key| PublicKey::decode(&key).ok());
        let invalid = || IoError::new(ErrorKind::InvalidData, "not a public key");
        Ok(Self(key.ok_or_else(invalid)?))
    }

    /// `signature` is written as `tauri signer sign` does.
    pub fn verify(&self, signed: &[u8], signature: &[u8]) -> Result<()> {
        let signature = str::from_utf8(signature).ok().and_then(unwrap);
        let signature = signature.and_then(|text| Signature::decode(&text).ok());
        let signature = signature.ok_or(Error::Unsigned)?;
        let verified = self.0.verify(signed, &signature, false);
        verified.map_err(|_| Error::Unsigned)
    }
}

/// Tauri puts the lines of minisign into Base64.
fn unwrap(text: &str) -> Option<String> {
    String::from_utf8(STANDARD.decode(text.trim()).ok()?).ok()
}

use std::fs;
use std::io;
use std::path::PathBuf;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::de::Error;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use viiiv_host::save_private;

use crate::grant::Grant;

const KEY_BYTES: usize = 32;

pub(crate) fn encode(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

fn serialize<S: Serializer>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&encode(bytes))
}

fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<[u8; KEY_BYTES], D::Error> {
    let text = String::deserialize(deserializer)?;
    let bytes = URL_SAFE_NO_PAD.decode(text).map_err(D::Error::custom)?;
    bytes.try_into().map_err(|_| D::Error::custom("wrong size"))
}

/// Never shown, so it has no `Debug`.
#[derive(Clone, Serialize, Deserialize)]
#[serde(transparent)]
pub(crate) struct Secret(#[serde(with = "self")] [u8; KEY_BYTES]);

impl Secret {
    pub(crate) fn random() -> io::Result<Self> {
        let mut bytes = [0; KEY_BYTES];
        getrandom::fill(&mut bytes).map_err(io::Error::other)?;
        Ok(Self(bytes))
    }

    pub(crate) fn as_bytes(&self) -> &[u8; KEY_BYTES] {
        &self.0
    }
}

/// The public key of a device or the Host.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub(crate) struct DeviceKey(#[serde(with = "self")] [u8; KEY_BYTES]);

impl DeviceKey {
    pub(crate) fn as_bytes(&self) -> &[u8; KEY_BYTES] {
        &self.0
    }

    pub(crate) fn id(&self) -> String {
        encode(&self.0)
    }
}

impl TryFrom<&[u8]> for DeviceKey {
    type Error = std::array::TryFromSliceError;

    fn try_from(bytes: &[u8]) -> Result<Self, Self::Error> {
        bytes.try_into().map(Self)
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct KeyPair {
    pub(crate) public: DeviceKey,
    pub(crate) private: Secret,
}

impl KeyPair {
    pub(crate) fn random() -> io::Result<Self> {
        let pattern = "Noise_IK_25519_ChaChaPoly_SHA256".parse();
        let builder = snow::Builder::new(pattern.map_err(io::Error::other)?);
        let pair = builder.generate_keypair().map_err(io::Error::other)?;
        let bytes = |key: Vec<u8>| key.try_into().map_err(|_| io::ErrorKind::InvalidData);
        Ok(Self {
            public: DeviceKey(bytes(pair.public)?),
            private: Secret(bytes(pair.private)?),
        })
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Device {
    pub(crate) key: DeviceKey,
    pub(crate) name: String,
    /// Missing only in a file from before there were grants. A damaged one is no grant at all.
    #[serde(default = "Grant::everything")]
    pub(crate) grant: Grant,
}

/// The word instead of an address, so that the address of the official relay can change.
const OFFICIAL: &str = "official";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub(crate) enum Relay {
    /// Lets in only a Host with an account.
    Official,
    Own(String),
}

impl From<String> for Relay {
    fn from(text: String) -> Self {
        if text == OFFICIAL {
            Self::Official
        } else {
            Self::Own(text)
        }
    }
}

impl From<Relay> for String {
    fn from(relay: Relay) -> Self {
        match relay {
            Relay::Official => OFFICIAL.to_owned(),
            Relay::Own(address) => address,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Settings {
    pub(crate) keys: KeyPair,
    /// Proves to the relay that this is the Host of its room.
    pub(crate) room_secret: Secret,
    pub(crate) relay: Option<Relay>,
    pub(crate) devices: Vec<Device>,
}

/// The keys and the paired devices of this PC. The file must be out of reach of plugins and projects.
pub(crate) struct Store {
    path: PathBuf,
    settings: Settings,
    /// How many changes are saved before one is refused.
    #[cfg(test)]
    pub(crate) refused_after: Option<usize>,
}

impl Store {
    /// A damaged file counts as no pairings, so every device has to be paired again.
    pub(crate) fn open(path: PathBuf) -> io::Result<Self> {
        let saved = match fs::read(&path) {
            Ok(json) => serde_json::from_slice(&json).ok(),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(error),
        };
        if let Some(settings) = saved {
            return Ok(Self {
                path,
                settings,
                #[cfg(test)]
                refused_after: None,
            });
        }
        let settings = Settings {
            keys: KeyPair::random()?,
            room_secret: Secret::random()?,
            relay: None,
            devices: Vec::new(),
        };
        let store = Self {
            path,
            settings,
            #[cfg(test)]
            refused_after: None,
        };
        store.save(&store.settings)?;
        Ok(store)
    }

    pub(crate) fn settings(&self) -> &Settings {
        &self.settings
    }

    pub(crate) fn device(&self, key: &DeviceKey) -> Option<&Device> {
        self.settings
            .devices
            .iter()
            .find(|device| device.key == *key)
    }

    pub(crate) fn change(&mut self, change: impl FnOnce(&mut Settings)) -> io::Result<()> {
        let mut settings = self.settings.clone();
        change(&mut settings);
        #[cfg(test)]
        {
            let left = self.refused_after.take();
            if left == Some(0) {
                return Err(io::ErrorKind::StorageFull.into());
            }
            self.refused_after = left.map(|left| left - 1);
        }
        self.save(&settings)?;
        self.settings = settings;
        Ok(())
    }

    fn save(&self, settings: &Settings) -> io::Result<()> {
        save_private(&self.path, &serde_json::to_vec_pretty(settings)?)
    }
}

#[cfg(test)]
mod tests {
    use viiiv_host::{Role, ScriptKey};

    use super::*;
    use crate::grant::Scope;

    #[test]
    fn keys_and_devices_survive_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("app/remote.json");
        let mut store = Store::open(path.clone()).unwrap();
        let key = KeyPair::random().unwrap().public;
        let grant = Grant {
            role: Role::Guest,
            scope: Scope::Scripts([ScriptKey::default()].into()),
        };
        let device = Device {
            key,
            name: "phone".to_owned(),
            grant: grant.clone(),
        };
        store
            .change(|settings| settings.devices.push(device))
            .unwrap();

        let opened = Store::open(path.clone()).unwrap();
        assert_eq!(opened.device(&key).unwrap().name, "phone");
        assert_eq!(opened.device(&key).unwrap().grant, grant);
        let private = |store: &Store| *store.settings().keys.private.as_bytes();
        assert_eq!(private(&opened), private(&store));

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(path.metadata().unwrap().permissions().mode() & 0o077, 0);
        }

        let saved = fs::read(&path).unwrap();
        let mut json: serde_json::Value = serde_json::from_slice(&saved).unwrap();
        let device = json["devices"][0].as_object_mut().unwrap();
        device.remove("grant").unwrap();
        fs::write(&path, json.to_string()).unwrap();
        let old = Store::open(path.clone()).unwrap();
        assert_eq!(old.device(&key).unwrap().grant, Grant::everything());
        assert_eq!(private(&old), private(&store));

        json["devices"][0]["grant"] = serde_json::json!({ "role": "guest" });
        fs::write(&path, json.to_string()).unwrap();
        assert!(Store::open(path.clone()).unwrap().device(&key).is_none());

        fs::write(&path, "{").unwrap();
        let damaged = Store::open(path).unwrap();
        assert!(damaged.device(&key).is_none());
        assert_ne!(private(&damaged), private(&store));
    }
}

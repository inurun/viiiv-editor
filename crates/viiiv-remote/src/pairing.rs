use std::io;
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use crate::grant::Grant;
use crate::store::{DeviceKey, Secret, Settings, encode};

const PREFIX: &str = "viiiv1:";
const LIFETIME: Duration = Duration::from_mins(5);

/// The name of the room on the relay. Only the holder of the secret can host it.
pub(crate) fn room(settings: &Settings) -> [u8; 32] {
    Sha256::digest(settings.room_secret.as_bytes()).into()
}

/// One pairing code. It pairs one device.
pub(crate) struct Offer {
    pub(crate) secret: Secret,
    pub(crate) code: String,
    /// What the device gets. The code itself does not say it, so nobody can change it.
    pub(crate) grant: Grant,
    until: Instant,
    /// The device that used the code. It may try again, in case it missed that it was paired.
    pub(crate) device: Option<DeviceKey>,
}

impl Offer {
    pub(crate) fn new(settings: &Settings, relay: &str, grant: Grant) -> io::Result<Self> {
        let secret = Secret::random()?;
        let parts = [
            settings.keys.public.as_bytes(),
            secret.as_bytes(),
            &room(settings),
            relay.as_bytes(),
        ];
        Ok(Self {
            code: format!("{PREFIX}{}", encode(&parts.concat())),
            secret,
            grant,
            until: Instant::now() + LIFETIME,
            device: None,
        })
    }

    pub(crate) fn remaining(&self) -> Option<Duration> {
        self.until.checked_duration_since(Instant::now())
    }

    pub(crate) fn is_for(&self, device: &DeviceKey) -> bool {
        self.remaining().is_some() && self.device.is_none_or(|used| used == *device)
    }
}

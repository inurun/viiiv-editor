use std::sync::{Mutex, MutexGuard, PoisonError};

use snow::{Builder, TransportState};

use crate::store::{DeviceKey, KeyPair, Secret};

const PAIRING: &str = "Noise_IKpsk2_25519_ChaChaPoly_SHA256";
const CONNECTION: &str = "Noise_IK_25519_ChaChaPoly_SHA256";
const PROLOGUE: &[u8] = b"viiiv remote 3";
const TAG_BYTES: usize = 16;
/// Small enough for a phone to decrypt one within a frame of its screen.
const FRAGMENT_BYTES: usize = 16 << 10;
const MAX_MESSAGE_BYTES: usize = 1 << 20;

const MORE: u8 = 0;
const END_OF_JSON: u8 = 1;
const END_OF_BYTES: u8 = 2;

/// Why a device is turned away. It never learns more, since anybody can ask.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Refused;

impl From<snow::Error> for Refused {
    fn from(_: snow::Error) -> Self {
        Self
    }
}

/// The first message of a device. It proves nothing until the device answers our reply, since it may be a copy.
pub(crate) enum Greeting<'a> {
    Pairing(&'a [u8]),
    Connection(&'a [u8]),
}

impl<'a> Greeting<'a> {
    pub(crate) fn parse(frame: &'a [u8]) -> Result<Self, Refused> {
        match frame.split_first() {
            Some((1, message)) => Ok(Self::Pairing(message)),
            Some((2, message)) => Ok(Self::Connection(message)),
            _ => Err(Refused),
        }
    }
}

pub(crate) struct Accepted {
    pub(crate) channel: Channel,
    pub(crate) device: DeviceKey,
    pub(crate) reply: Vec<u8>,
}

/// `secret` is the one of the pairing code, if the device wants to be paired.
pub(crate) fn accept(
    host: &KeyPair,
    secret: Option<&Secret>,
    message: &[u8],
) -> Result<Accepted, Refused> {
    let pattern = secret.map_or(CONNECTION, |_| PAIRING);
    let builder = Builder::new(pattern.parse()?)
        .prologue(PROLOGUE)?
        .local_private_key(host.private.as_bytes())?;
    let mut handshake = match secret {
        Some(secret) => builder.psk(2, secret.as_bytes())?,
        None => builder,
    }
    .build_responder()?;

    let mut payload = vec![0; message.len()];
    if handshake.read_message(message, &mut payload)? > 0 {
        return Err(Refused);
    }
    let device = handshake.get_remote_static().ok_or(Refused)?;
    let device = DeviceKey::try_from(device).map_err(|_| Refused)?;
    let mut reply = vec![0; 128];
    let length = handshake.write_message(&[], &mut reply)?;
    reply.truncate(length);
    Ok(Accepted {
        channel: Channel(Mutex::new(handshake.into_transport_mode()?)),
        device,
        reply,
    })
}

/// Each direction counts its frames, so a frame that is changed, repeated, lost or out of order ends the channel.
pub(crate) struct Channel(Mutex<TransportState>);

impl Channel {
    pub(crate) fn seal(&self, fragment: &[u8]) -> Result<Vec<u8>, Refused> {
        let mut frame = vec![0; fragment.len() + TAG_BYTES];
        self.state().write_message(fragment, &mut frame)?;
        Ok(frame)
    }

    pub(crate) fn open(&self, frame: &[u8]) -> Result<Vec<u8>, Refused> {
        let mut fragment = vec![0; frame.len()];
        let length = self.state().read_message(frame, &mut fragment)?;
        fragment.truncate(length);
        Ok(fragment)
    }

    fn state(&self) -> MutexGuard<'_, TransportState> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Content {
    Json,
    Bytes,
}

pub(crate) fn fragments(content: Content, message: &[u8]) -> impl Iterator<Item = Vec<u8>> {
    let count = message.len().div_ceil(FRAGMENT_BYTES).max(1);
    (0..count).map(move |at| {
        let start = at * FRAGMENT_BYTES;
        let end = message.len().min(start + FRAGMENT_BYTES);
        let kind = match content {
            _ if at + 1 < count => MORE,
            Content::Json => END_OF_JSON,
            Content::Bytes => END_OF_BYTES,
        };
        [&[kind], &message[start..end]].concat()
    })
}

/// Puts the fragments from a device together. Devices send only JSON.
#[derive(Default)]
pub(crate) struct Assembly(Vec<u8>);

impl Assembly {
    pub(crate) fn add(&mut self, fragment: &[u8]) -> Result<Option<Vec<u8>>, Refused> {
        let (kind, part) = fragment.split_first().ok_or(Refused)?;
        if self.0.len() + part.len() > MAX_MESSAGE_BYTES {
            return Err(Refused);
        }
        self.0.extend_from_slice(part);
        match *kind {
            MORE => Ok(None),
            END_OF_JSON => Ok(Some(std::mem::take(&mut self.0))),
            _ => Err(Refused),
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use snow::HandshakeState;

    use super::*;

    /// The other end, made of the same library.
    pub(crate) fn greet(device: &KeyPair, host: &DeviceKey, secret: Option<&Secret>) -> Greeter {
        let pattern = secret.map_or(CONNECTION, |_| PAIRING);
        let builder = Builder::new(pattern.parse().unwrap())
            .prologue(PROLOGUE)
            .unwrap()
            .local_private_key(device.private.as_bytes())
            .unwrap()
            .remote_public_key(host.as_bytes())
            .unwrap();
        let mut handshake = match secret {
            Some(secret) => builder.psk(2, secret.as_bytes()).unwrap(),
            None => builder,
        }
        .build_initiator()
        .unwrap();
        let mut message = vec![0; 256];
        let length = handshake.write_message(&[], &mut message).unwrap();
        message.truncate(length);
        Greeter { handshake, message }
    }

    pub(crate) struct Greeter {
        handshake: HandshakeState,
        pub(crate) message: Vec<u8>,
    }

    impl Greeter {
        pub(crate) fn finish(mut self, reply: &[u8]) -> Result<Channel, Refused> {
            self.handshake.read_message(reply, &mut [0; 256])?;
            Ok(Channel(Mutex::new(self.handshake.into_transport_mode()?)))
        }
    }

    fn connect(secret: Option<&Secret>) -> (Channel, Channel) {
        let (host, device) = (KeyPair::random().unwrap(), KeyPair::random().unwrap());
        let greeter = greet(&device, &host.public, secret);
        let accepted = accept(&host, secret, &greeter.message).unwrap();
        assert_eq!(accepted.device, device.public);
        (greeter.finish(&accepted.reply).unwrap(), accepted.channel)
    }

    #[test]
    fn both_ends_read_each_other() {
        for secret in [None, Some(&Secret::random().unwrap())] {
            let (device, host) = connect(secret);
            for text in [b"first".as_slice(), b"", b"second"] {
                assert_eq!(host.open(&device.seal(text).unwrap()).unwrap(), text);
                assert_eq!(device.open(&host.seal(text).unwrap()).unwrap(), text);
            }
        }
    }

    #[test]
    fn a_changed_repeated_or_reordered_frame_is_refused() {
        let (device, host) = connect(None);
        let frame = device.seal(b"text").unwrap();
        for at in 0..frame.len() {
            let mut changed = frame.clone();
            changed[at] ^= 1;
            assert_eq!(host.open(&changed), Err(Refused));
        }
        let next = device.seal(b"next").unwrap();
        assert_eq!(host.open(&next), Err(Refused));
        assert_eq!(host.open(&frame).unwrap(), b"text");
        assert_eq!(host.open(&frame), Err(Refused));
        assert_eq!(device.open(&next), Err(Refused), "sent back to its sender");
        assert_eq!(host.open(&next).unwrap(), b"next");
    }

    #[test]
    fn a_wrong_key_or_secret_does_not_connect() {
        let (host, other) = (KeyPair::random().unwrap(), KeyPair::random().unwrap());
        let device = KeyPair::random().unwrap();
        let greeter = greet(&device, &other.public, None);
        assert!(accept(&host, None, &greeter.message).is_err());

        let (secret, wrong) = (Secret::random().unwrap(), Secret::random().unwrap());
        let greeter = greet(&device, &host.public, Some(&wrong));
        let accepted = accept(&host, Some(&secret), &greeter.message).unwrap();
        assert!(greeter.finish(&accepted.reply).is_err());
        let greeter = greet(&device, &host.public, Some(&secret));
        assert!(accept(&host, None, &greeter.message).is_err());
    }

    #[test]
    fn a_message_of_any_size_survives_its_fragments() {
        for length in [0, 1, FRAGMENT_BYTES, FRAGMENT_BYTES + 1, MAX_MESSAGE_BYTES] {
            let message = vec![7; length];
            let mut assembly = Assembly::default();
            let mut whole = Vec::new();
            for fragment in fragments(Content::Json, &message) {
                whole.extend(assembly.add(&fragment).unwrap());
            }
            assert_eq!(whole, [message]);
        }
        let mut assembly = Assembly::default();
        let mut parts = fragments(Content::Json, &[7; MAX_MESSAGE_BYTES + 1]).collect::<Vec<_>>();
        let last = parts.pop().unwrap();
        for part in parts {
            assert_eq!(assembly.add(&part), Ok(None));
        }
        assert_eq!(assembly.add(&last), Err(Refused));
    }
}

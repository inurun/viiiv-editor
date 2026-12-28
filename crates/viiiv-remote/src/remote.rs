use std::collections::HashMap;
use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde::Serialize;
use tokio::sync::{mpsc, watch};
use tracing::{info, warn};
use viiiv_host::{Desk, Reported};

use crate::guest::{Guest, Ledger, Outlet};
use crate::link::{self, Link};
use crate::pairing::{Offer, room};
use crate::store::{Device, DeviceKey, KeyPair, Secret, Settings, Store, encode};

const MAX_NAME_CHARS: usize = 50;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceView {
    pub id: String,
    pub name: String,
    pub is_connected: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OfferView {
    pub code: String,
    pub seconds: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteView {
    pub relay: Option<String>,
    pub link: Link,
    pub devices: Vec<DeviceView>,
    /// Nothing after a device was paired with it.
    pub offer: Option<OfferView>,
}

struct State {
    store: Store,
    link: Link,
    offer: Option<Offer>,
    /// A device has one guest at most. The number tells it from an earlier one.
    guests: HashMap<DeviceKey, (u64, Guest)>,
    ledgers: HashMap<DeviceKey, Arc<Mutex<Ledger>>>,
}

type Watcher = Box<dyn Fn() + Send>;

/// The devices that may work on what is open on this PC.
pub struct Remote {
    desk: Arc<Desk>,
    state: Mutex<State>,
    relay: watch::Sender<Option<String>>,
    dismissed: mpsc::UnboundedSender<DeviceKey>,
    watcher: Mutex<Watcher>,
}

impl Remote {
    /// `dir` is the folder for data of this app on this PC.
    pub fn start(desk: Arc<Desk>, dir: &Path) -> io::Result<Arc<Self>> {
        let store = Store::open(dir.join("remote.json"))?;
        let (relay, relays) = watch::channel(store.settings().relay.clone());
        let (dismissed, dismissals) = mpsc::unbounded_channel();
        let remote = Arc::new(Self {
            desk: desk.clone(),
            state: Mutex::new(State {
                store,
                link: Link::Off,
                offer: None,
                guests: HashMap::new(),
                ledgers: HashMap::new(),
            }),
            relay,
            dismissed,
            watcher: Mutex::new(Box::new(|| {})),
        });
        let watched = Arc::downgrade(&remote);
        desk.watch("remote", move |_| {
            if let Some(remote) = watched.upgrade() {
                let state = remote.state();
                state.guests.values().for_each(|(_, guest)| guest.changed());
            }
        });
        let watched = Arc::downgrade(&remote);
        desk.watch_store("remote", move || {
            if let Some(remote) = watched.upgrade() {
                let state = remote.state();
                let guests = state.guests.values();
                guests.for_each(|(_, guest)| guest.store_changed());
            }
        });
        link::start(Arc::downgrade(&remote), relays, dismissals)?;
        Ok(remote)
    }

    /// `changed` runs whenever the view may have changed. A later watcher replaces this one.
    pub fn watch(&self, changed: impl Fn() + Send + 'static) {
        *self.watcher.lock().unwrap_or_else(PoisonError::into_inner) = Box::new(changed);
    }

    pub fn view(&self) -> RemoteView {
        let state = self.state();
        let State {
            store,
            link,
            offer,
            guests,
            ..
        } = &*state;
        let view = |device: &Device| DeviceView {
            id: device.key.id(),
            name: device.name.clone(),
            is_connected: guests.contains_key(&device.key),
        };
        let open = offer.as_ref().filter(|offer| offer.device.is_none());
        RemoteView {
            relay: store.settings().relay.clone(),
            link: link.clone(),
            devices: store.settings().devices.iter().map(view).collect(),
            offer: open.and_then(|offer| {
                Some(OfferView {
                    code: offer.code.clone(),
                    seconds: offer.remaining()?.as_secs(),
                })
            }),
        }
    }

    /// Nothing turns the connection off. Devices know the relay only from their pairing code.
    pub fn set_relay(&self, relay: Option<String>) -> Reported<()> {
        let relay = relay.map(|relay| link::parse(&relay)).transpose()?;
        self.change(|state| {
            state.offer = None;
            state
                .store
                .change(|settings| settings.relay.clone_from(&relay))
        })?;
        info!(is_on = relay.is_some(), "relay changed");
        self.relay.send_replace(relay);
        Ok(())
    }

    /// Makes a new pairing code. The one before does not work anymore.
    pub fn offer(&self) -> Reported<()> {
        self.change(|state| {
            let settings = state.store.settings();
            let relay = settings
                .relay
                .as_deref()
                .ok_or(io::ErrorKind::NotConnected)?;
            state.offer = Some(Offer::new(settings, relay)?);
            Ok(())
        })
    }

    pub fn cancel_offer(&self) {
        self.state().offer = None;
        self.changed();
    }

    /// Ends the pairing and the connection of the device.
    pub fn revoke(&self, id: &str) -> Reported<()> {
        self.change(|state| {
            let devices = &state.store.settings().devices;
            let Some(key) = devices
                .iter()
                .map(|device| device.key)
                .find(|key| key.id() == id)
            else {
                return Ok(());
            };
            let keep = |settings: &mut Settings| settings.devices.retain(|other| other.key != key);
            state.store.change(keep)?;
            state.offer.take_if(|offer| offer.device == Some(key));
            state.guests.remove(&key);
            state.ledgers.remove(&key);
            let _ = self.dismissed.send(key);
            info!("device revoked");
            Ok(())
        })
    }

    pub(crate) fn keys(&self) -> KeyPair {
        self.state().store.settings().keys.clone()
    }

    /// The name of the room and what proves that it is ours.
    pub(crate) fn room(&self) -> (String, String) {
        let state = self.state();
        let settings = state.store.settings();
        let secret = encode(settings.room_secret.as_bytes());
        (encode(&room(settings)), secret)
    }

    pub(crate) fn offered(&self) -> Option<Secret> {
        let state = self.state();
        let offer = state.offer.as_ref();
        let offer = offer.filter(|offer| offer.remaining().is_some());
        offer.map(|offer| offer.secret.clone())
    }

    pub(crate) fn is_paired(&self, device: &DeviceKey) -> bool {
        self.state().store.device(device).is_some()
    }

    /// Lets the device in, unless it is not paired and cannot be.
    /// `offered` is the secret of the pairing code that the device proved to know.
    pub(crate) fn welcome(
        &self,
        number: u64,
        device: DeviceKey,
        offered: Option<&Secret>,
        name: &str,
        outlet: Outlet,
    ) -> bool {
        let mut state = self.state();
        if let Some(secret) = offered {
            let is_offered = |offer: &&mut Offer| {
                offer.secret.as_bytes() == secret.as_bytes() && offer.is_for(&device)
            };
            let Some(offer) = state.offer.as_mut().filter(is_offered) else {
                return false;
            };
            offer.device = Some(device);
            let name = name.trim().chars().take(MAX_NAME_CHARS).collect();
            let saved = state.store.change(|settings| {
                settings.devices.retain(|other| other.key != device);
                settings.devices.push(Device { key: device, name });
            });
            if saved.is_err() {
                return false;
            }
        }
        if state.store.device(&device).is_none() {
            return false;
        }
        let ledger = state.ledgers.entry(device).or_default().clone();
        let salt = state.store.settings().room_secret.clone();
        let guest = Guest::start(self.desk.clone(), outlet, device.id(), ledger, salt);
        state.guests.insert(device, (number, guest));
        drop(state);
        info!(
            connection = number,
            is_new = offered.is_some(),
            "device connected"
        );
        self.changed();
        true
    }

    pub(crate) fn with_guest(&self, number: u64, device: &DeviceKey, run: impl FnOnce(&Guest)) {
        let state = self.state();
        let guest = state.guests.get(device);
        if let Some((_, guest)) = guest.filter(|(current, _)| *current == number) {
            run(guest);
        }
    }

    pub(crate) fn part(&self, number: u64, device: &DeviceKey) {
        let mut state = self.state();
        let is_current = |(current, _): &(u64, Guest)| *current == number;
        if state.guests.get(device).is_some_and(is_current) {
            state.guests.remove(device);
            drop(state);
            info!(connection = number, "device disconnected");
            self.changed();
        }
    }

    pub(crate) fn set_link(&self, link: Link) {
        let mut state = self.state();
        if state.link != link {
            match &link {
                Link::Failed(_) => warn!(state = link.name(), "relay link"),
                _ => info!(state = link.name(), "relay link"),
            }
            state.link = link;
            drop(state);
            self.changed();
        }
    }

    fn change(&self, change: impl FnOnce(&mut State) -> io::Result<()>) -> Reported<()> {
        change(&mut self.state()).map_err(|error| error.to_string())?;
        self.changed();
        Ok(())
    }

    fn changed(&self) {
        self.watcher.lock().unwrap_or_else(PoisonError::into_inner)();
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

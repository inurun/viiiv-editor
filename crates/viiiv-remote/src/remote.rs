use std::collections::HashMap;
use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use serde::Serialize;
use tokio::sync::{mpsc, watch};
use tracing::{info, warn};
use viiiv_host::{Account, Desk, ProjectId, Reported, ScriptId, ScriptKey};
use viiiv_plugin_host::is_shown;

use crate::channel::Refused;
use crate::grant::{Grant, Scope};
use crate::guest::{Guest, Outlet, Standing, Visit};
use crate::link::{self, Link, Route};
use crate::pairing::{Offer, room};
use crate::store::{Device, DeviceKey, KeyPair, Relay, Secret, Settings, Store, encode};
use crate::wire::FromDevice;

pub const OFFICIAL_RELAY: &str = "wss://relay.viiiv.inurun.work";

const MAX_NAME_CHARS: usize = 50;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceView {
    pub id: String,
    pub name: String,
    pub is_connected: bool,
    #[serde(flatten)]
    pub grant: Grant,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OfferView {
    pub code: String,
    pub seconds: u64,
    #[serde(flatten)]
    pub grant: Grant,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteView {
    /// An address, or `official`.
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
    standings: HashMap<DeviceKey, Arc<Standing>>,
    /// Whose account the link uses.
    user: Option<String>,
}

impl State {
    fn regrant(&mut self, device: DeviceKey, change: impl FnOnce(&mut Grant)) -> io::Result<()> {
        let found = self.store.device(&device).ok_or(io::ErrorKind::NotFound)?;
        let mut grant = found.grant.clone();
        change(&mut grant);
        self.store.change(|settings| {
            let mut devices = settings.devices.iter_mut();
            if let Some(found) = devices.find(|other| other.key == device) {
                found.grant.clone_from(&grant);
            }
        })?;
        if let Some(standing) = self.standings.get(&device) {
            standing.set_grant(Some(grant));
        }
        if let Some((_, guest)) = self.guests.get(&device) {
            guest.access_changed();
        }
        Ok(())
    }
}

/// Everybody at a script sees the name.
fn shown(name: &str) -> String {
    let is_seen = |c: &char| is_shown(c.encode_utf8(&mut [0; 4]), 1);
    let name: String = name.trim().chars().filter(is_seen).collect();
    name.chars().take(MAX_NAME_CHARS).collect()
}

type Watcher = Box<dyn Fn() + Send>;

/// The devices that may work on scripts of this PC.
pub struct Remote {
    me: Weak<Self>,
    desk: Arc<Desk>,
    account: Arc<Account>,
    /// The address of the official relay.
    official: String,
    state: Mutex<State>,
    relay: watch::Sender<Option<Relay>>,
    dismissed: mpsc::UnboundedSender<DeviceKey>,
    watchers: Mutex<HashMap<String, Watcher>>,
}

impl Remote {
    /// `official` is the address of the relay that gets the token of the account.
    /// `dir` is the folder for data of this app on this PC.
    pub fn start(
        desk: Arc<Desk>,
        account: Arc<Account>,
        official: &str,
        dir: &Path,
    ) -> io::Result<Arc<Self>> {
        let official = link::parse(official).map_err(io::Error::other)?;
        if !link::is_private(&official) {
            return Err(io::Error::other("the official relay needs wss"));
        }
        let store = Store::open(dir.join("remote.json"))?;
        let (relay, relays) = watch::channel(store.settings().relay.clone());
        let (dismissed, dismissals) = mpsc::unbounded_channel();
        let remote = Arc::new_cyclic(|me| Self {
            me: me.clone(),
            desk: desk.clone(),
            account: account.clone(),
            official,
            state: Mutex::new(State {
                store,
                link: Link::Off,
                offer: None,
                guests: HashMap::new(),
                standings: HashMap::new(),
                user: account.user_id(),
            }),
            relay,
            dismissed,
            watchers: Mutex::default(),
        });
        let watched = Arc::downgrade(&remote);
        desk.watch_projects("remote", move || {
            if let Some(remote) = watched.upgrade() {
                let state = remote.state();
                let guests = state.guests.values();
                guests.for_each(|(_, guest)| guest.access_changed());
            }
        });
        let watched = Arc::downgrade(&remote);
        desk.watch_store("remote", move || {
            if let Some(remote) = watched.upgrade() {
                remote.tell_guests();
            }
        });
        let watched = Arc::downgrade(&remote);
        account.watch("remote", move || {
            if let Some(remote) = watched.upgrade() {
                remote.account_changed();
            }
        });
        link::start(Arc::downgrade(&remote), relays, dismissals)?;
        Ok(remote)
    }

    fn tell_guests(&self) {
        let state = self.state();
        let guests = state.guests.values();
        guests.for_each(|(_, guest)| guest.store_changed());
    }

    fn account_changed(&self) {
        let user = self.account.user_id();
        let is_other = std::mem::replace(&mut self.state().user, user.clone()) != user;
        if is_other && *self.relay.borrow() == Some(Relay::Official) {
            // The link starts again with the same relay.
            self.relay.send_modify(|_| {});
        }
        self.tell_guests();
    }

    /// `changed` runs whenever the view may have changed.
    /// A later watcher of the same name replaces this one.
    pub fn watch(&self, name: &str, changed: impl Fn() + Send + 'static) {
        self.watchers().insert(name.to_owned(), Box::new(changed));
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
            grant: device.grant.clone(),
        };
        let open = offer.as_ref().filter(|offer| offer.device.is_none());
        RemoteView {
            relay: store.settings().relay.clone().map(String::from),
            link: link.clone(),
            devices: store.settings().devices.iter().map(view).collect(),
            offer: open.and_then(|offer| {
                Some(OfferView {
                    code: offer.code.clone(),
                    seconds: offer.remaining()?.as_secs(),
                    grant: offer.grant.clone(),
                })
            }),
        }
    }

    /// Nothing turns the connection off. Devices know the relay only from their pairing code.
    pub fn set_relay(&self, relay: Option<String>) -> Reported<()> {
        let parse = |relay: String| match Relay::from(relay.trim().to_owned()) {
            Relay::Official => Ok(Relay::Official),
            Relay::Own(address) => link::parse(&address).map(|address| {
                if address == self.official {
                    Relay::Official
                } else {
                    Relay::Own(address)
                }
            }),
        };
        let relay = relay.map(parse).transpose()?;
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

    /// Makes a new pairing code for one device, which gets `grant`. The one before does not work anymore.
    pub fn offer(&self, grant: Grant) -> Reported<()> {
        if grant.is_empty() {
            return Err("choose what to share first".to_owned());
        }
        self.change(|state| {
            let settings = state.store.settings();
            let relay = settings.relay.as_ref().ok_or(io::ErrorKind::NotConnected)?;
            state.offer = Some(Offer::new(settings, self.address(relay), grant)?);
            Ok(())
        })
    }

    pub fn cancel_offer(&self) {
        self.state().offer = None;
        self.changed();
    }

    /// Changes what the device may do. Once this returns, it edits nothing beyond `grant`, and gets nothing
    /// more than what was already on its way.
    pub fn set_grant(&self, id: &str, grant: &Grant) -> Reported<()> {
        self.change(|state| {
            let devices = &state.store.settings().devices;
            let device = devices.iter().find(|device| device.key.id() == id);
            let key = device.ok_or(io::ErrorKind::NotFound)?.key;
            state.regrant(key, |changed| changed.clone_from(grant))?;
            info!("grant changed");
            Ok(())
        })
    }

    /// Lets a device into the project that it has just made.
    pub(crate) fn share_created(&self, device: &DeviceKey, project: &ProjectId) -> Reported<()> {
        self.change(|state| {
            state.regrant(*device, |grant| {
                if let Scope::Projects(projects) = &mut grant.scope {
                    projects.insert(project.clone());
                }
            })
        })
    }

    /// The devices that the script was shared with by its name keep it.
    /// Those that were allowed an earlier script of the new name do not get this one.
    pub fn rename_script(&self, key: &ScriptKey, to: ScriptId) -> Reported<ScriptKey> {
        self.desk.check_rename(key, &to)?;
        let old = ScriptKey {
            project: key.project.clone(),
            script: to.clone(),
        };
        let devices = self.withdraw(key)?;
        let others = self.withdraw(&old);
        let others = others.or_else(|error| self.share(&devices, key).and(Err(error)))?;
        let renamed = self.desk.rename_script(key, to);
        let kept = renamed.as_ref().unwrap_or(key);
        let mut shared = self.share(&devices, kept);
        if renamed.is_err() {
            shared = shared.and(self.share(&others, &old));
        }
        renamed.and_then(|renamed| shared.map(|()| renamed))
    }

    /// Nobody gets a later script of the same name.
    pub fn delete_script(&self, key: &ScriptKey) -> Reported<()> {
        let devices = self.withdraw(key)?;
        let deleted = self.desk.delete_script(key);
        if deleted.is_err() {
            self.share(&devices, key)?;
        }
        deleted
    }

    /// Takes the script out of all grants that name it. This comes before the script changes, so that a crash
    /// leaves a device with too little rather than with another script.
    fn withdraw(&self, key: &ScriptKey) -> Reported<Vec<DeviceKey>> {
        self.change(|state| {
            state.offer.take_if(|offer| offer.grant.names(key));
            let devices = state.store.settings().devices.iter();
            let named = devices.filter(|device| device.grant.names(key));
            let named: Vec<_> = named.map(|device| device.key).collect();
            for device in &named {
                state.regrant(*device, |grant| {
                    if let Scope::Scripts(scripts) = &mut grant.scope {
                        scripts.remove(key);
                    }
                })?;
            }
            Ok(named)
        })
    }

    fn share(&self, devices: &[DeviceKey], key: &ScriptKey) -> Reported<()> {
        self.change(|state| {
            for device in devices {
                // It may have been revoked meanwhile.
                if state.store.device(device).is_none() {
                    continue;
                }
                state.regrant(*device, |grant| {
                    if let Scope::Scripts(scripts) = &mut grant.scope {
                        scripts.insert(key.clone());
                    }
                })?;
            }
            Ok(())
        })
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
            if let Some(standing) = state.standings.remove(&key) {
                standing.set_grant(None);
            }
            let _ = self.dismissed.send(key);
            info!("device revoked");
            Ok(())
        })
    }

    pub(crate) fn keys(&self) -> KeyPair {
        self.state().store.settings().keys.clone()
    }

    fn address<'a>(&'a self, relay: &'a Relay) -> &'a str {
        match relay {
            Relay::Official => &self.official,
            Relay::Own(address) => address,
        }
    }

    pub(crate) fn route(&self, relay: &Relay) -> Route {
        let state = self.state();
        let settings = state.store.settings();
        Route {
            relay: self.address(relay).to_owned(),
            room: encode(&room(settings)),
            secret: encode(settings.room_secret.as_bytes()),
            account: (*relay == Relay::Official).then(|| self.account.clone()),
        }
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
            // The grant may have changed since the device used the code for the first time.
            let is_repeated = offer.device == Some(device);
            offer.device = Some(device);
            let paired = Device {
                key: device,
                name: shown(name),
                grant: offer.grant.clone(),
            };
            if !is_repeated {
                let saved = state.store.change(|settings| {
                    settings.devices.retain(|other| other.key != device);
                    settings.devices.push(paired);
                });
                if saved.is_err() {
                    state.offer = None;
                    return false;
                }
            }
        }
        let Some(Device { name, grant, .. }) = state.store.device(&device).cloned() else {
            return false;
        };
        let standing = state.standings.entry(device).or_default().clone();
        standing.set_grant(Some(grant));
        let guest = Guest::start(Visit {
            remote: self.me.clone(),
            // The number from the relay is random.
            order: self.desk.next_number(),
            desk: self.desk.clone(),
            account: self.account.clone(),
            outlet,
            device,
            name,
            standing,
        });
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

    /// Fails if the device sends more than its guest may keep waiting. Does nothing for a guest that is gone.
    pub(crate) fn receive(
        &self,
        number: u64,
        device: &DeviceKey,
        message: FromDevice,
    ) -> Result<(), Refused> {
        let state = self.state();
        let guest = state.guests.get(device);
        match guest.filter(|(current, _)| *current == number) {
            Some((_, guest)) => guest.receive(message),
            None => Ok(()),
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

    fn change<T>(&self, change: impl FnOnce(&mut State) -> io::Result<T>) -> Reported<T> {
        let done = change(&mut self.state()).map_err(|error| error.to_string())?;
        self.changed();
        Ok(done)
    }

    #[cfg(test)]
    pub(crate) fn refuse_after(&self, changes: usize) {
        self.state().store.refused_after = Some(changes);
    }

    fn changed(&self) {
        self.watchers().values().for_each(|changed| changed());
    }

    fn watchers(&self) -> MutexGuard<'_, HashMap<String, Watcher>> {
        self.watchers.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

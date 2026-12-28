use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};
use tracing::warn;
use viiiv_host::{Reported, ScriptKey, save_private};

/// What this PC keeps about one Host. The keys mean the same as in `packages/remote`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Pairing {
    relay: String,
    room: String,
    host_key: String,
    device_key: String,
    secret: Option<String>,
}

/// A Host of another PC that this PC works with.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct JoinedHost {
    pub(crate) id: String,
    pub(crate) name: String,
    /// What the others at the Host call this PC.
    me: String,
    pairing: Pairing,
    last: Option<ScriptKey>,
}

/// All that other windows may know, because the rest would let them in.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct JoinedName {
    id: String,
    name: String,
}

pub(crate) struct Joined {
    path: PathBuf,
    /// Held while the file is read and written.
    turn: Mutex<()>,
}

impl Joined {
    pub(crate) fn new(dir: &Path) -> Self {
        Self {
            path: dir.join("joined.json"),
            turn: Mutex::default(),
        }
    }

    pub(crate) fn names(&self) -> Reported<Vec<JoinedName>> {
        let _turn = self.turn();
        let names = self.read()?.into_iter().map(|host| JoinedName {
            id: host.id,
            name: host.name,
        });
        Ok(names.collect())
    }

    pub(crate) fn find(&self, id: &str) -> Reported<JoinedHost> {
        let _turn = self.turn();
        let found = self.read()?.into_iter().find(|host| host.id == id);
        found.ok_or_else(|| "this PC does not know that Host".to_owned())
    }

    pub(crate) fn save(&self, host: JoinedHost) -> Reported<()> {
        self.change(|hosts| {
            hosts.retain(|other| other.id != host.id);
            hosts.push(host);
        })
    }

    /// The window may still use `secret` though this PC has joined again with another one, which stays.
    pub(crate) fn paired(&self, id: &str, secret: &str) -> Reported<()> {
        self.update(id, |host| {
            host.pairing.secret.take_if(|known| known == secret);
        })
    }

    pub(crate) fn opened(&self, id: &str, last: ScriptKey) -> Reported<()> {
        self.update(id, |host| host.last = Some(last))
    }

    /// Does nothing if the Host was forgotten meanwhile.
    fn update(&self, id: &str, update: impl FnOnce(&mut JoinedHost)) -> Reported<()> {
        self.change(|hosts| {
            if let Some(found) = hosts.iter_mut().find(|host| host.id == id) {
                update(found);
            }
        })
    }

    pub(crate) fn forget(&self, id: &str) -> Reported<()> {
        self.change(|hosts| hosts.retain(|host| host.id != id))
    }

    fn change(&self, change: impl FnOnce(&mut Vec<JoinedHost>)) -> Reported<()> {
        let _turn = self.turn();
        let mut hosts = self.read()?;
        change(&mut hosts);
        let json = serde_json::to_vec_pretty(&hosts).map_err(|error| error.to_string())?;
        save_private(&self.path, &json).map_err(|error| error.to_string())
    }

    fn read(&self) -> Reported<Vec<JoinedHost>> {
        match fs::read(&self.path) {
            Ok(json) => serde_json::from_slice(&json).or_else(|_| {
                warn!("damaged list of joined Hosts set aside");
                let aside = self.path.with_added_extension("damaged");
                fs::rename(&self.path, aside).map_err(|error| error.to_string())?;
                Ok(Vec::new())
            }),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(error) => Err(error.to_string()),
        }
    }

    fn turn(&self) -> MutexGuard<'_, ()> {
        self.turn.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host(id: &str, name: &str) -> JoinedHost {
        let json = serde_json::json!({
            "id": id, "name": name, "me": "PC", "last": null,
            "pairing": {
                "relay": "ws://localhost", "room": id, "hostKey": "a", "deviceKey": "b",
                "secret": null,
            },
        });
        serde_json::from_value(json).unwrap()
    }

    #[test]
    fn joined_hosts_survive_a_restart_and_only_their_names_are_listed() {
        let dir = tempfile::tempdir().unwrap();
        let joined = Joined::new(dir.path());
        assert_eq!(joined.names().unwrap(), []);
        joined.save(host("a", "first")).unwrap();
        joined.save(host("b", "second")).unwrap();
        joined.save(host("a", "again")).unwrap();

        let joined = Joined::new(dir.path());
        joined.forget("b").unwrap();
        joined.opened("b", ScriptKey::default()).unwrap();
        assert!(joined.find("b").is_err());
        assert_eq!(joined.find("a").unwrap().name, "again");
        let names = serde_json::to_string(&joined.names().unwrap()).unwrap();
        assert_eq!(names, r#"[{"id":"a","name":"again"}]"#);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(dir.path().join("joined.json")).unwrap();
            assert_eq!(mode.permissions().mode() & 0o077, 0);
        }
    }

    #[test]
    fn a_window_from_before_leaves_the_keys_of_a_new_pairing_alone() {
        let dir = tempfile::tempdir().unwrap();
        let joined = Joined::new(dir.path());
        let mut again = host("a", "again");
        again.pairing.device_key = "new".to_owned();
        again.pairing.secret = Some("new".to_owned());
        joined.save(again).unwrap();

        joined.paired("a", "old").unwrap();
        joined.opened("a", ScriptKey::default()).unwrap();
        let found = joined.find("a").unwrap();
        assert_eq!(found.pairing.device_key, "new");
        assert_eq!(found.pairing.secret.as_deref(), Some("new"));
        assert!(found.last == Some(ScriptKey::default()));
        joined.paired("a", "new").unwrap();
        assert_eq!(joined.find("a").unwrap().pairing.secret, None);
    }

    #[test]
    fn a_damaged_list_is_set_aside() {
        let dir = tempfile::tempdir().unwrap();
        let joined = Joined::new(dir.path());
        fs::write(dir.path().join("joined.json"), "{").unwrap();
        assert_eq!(joined.names().unwrap(), []);
        let aside = dir.path().join("joined.json.damaged");
        assert_eq!(fs::read_to_string(aside).unwrap(), "{");
        joined.save(host("a", "first")).unwrap();
        assert!(joined.find("a").is_ok());
    }
}
